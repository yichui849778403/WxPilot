use crate::capture::{capture_raw_bgra_only, capture_window_client, compute_screen_diff};
use crate::config::{generate_auth_token, parse_bind_ip, save_config};
use crate::input::{
    check_control_gate, click_client_phys, input_text_stealth, resolve_client_phys,
    scroll_client_phys, send_named_key,
};
use crate::ocr::{find_ocr_target, run_ocr_on_bgra};
use crate::state::{AppState, ClickMarker, SnapshotData};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Local;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;
use uuid::Uuid;

const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];
const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";

#[derive(Clone)]
pub struct McpContext {
    pub app: Arc<AppState>,
    pub sse_sessions: Arc<RwLock<HashMap<String, mpsc::Sender<String>>>>,
    pub action_lock: Arc<AsyncMutex<()>>,
    pub auth_required: bool,
    pub bind_host: String,
    pub bind_port: u16,
}

#[derive(Debug, Default, Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SseMessageQuery {
    #[serde(rename = "sessionId")]
    session_id: String,
    token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthSource {
    NotRequired,
    Query(String),
    BearerHeader,
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct ToolExecution {
    content: Vec<Value>,
    #[serde(rename = "isError")]
    is_error: bool,
}

pub fn build_mcp_router(
    app: Arc<AppState>,
    auth_required: bool,
    bind_host: String,
    bind_port: u16,
) -> Router {
    let ctx = McpContext {
        app,
        sse_sessions: Arc::new(RwLock::new(HashMap::new())),
        action_lock: Arc::new(AsyncMutex::new(())),
        auth_required,
        bind_host,
        bind_port,
    };

    Router::new()
        .route("/mcp", post(handle_streamable_http).delete(handle_mcp_delete))
        .route("/sse", get(handle_legacy_sse))
        .route("/messages", post(handle_legacy_messages))
        .route("/health", get(handle_health))
        .with_state(ctx)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get("authorization")?.to_str().ok()?.trim();
    if raw.len() > 7 && raw[..7].eq_ignore_ascii_case("bearer ") {
        let tok = raw[7..].trim();
        if !tok.is_empty() {
            return Some(tok);
        }
    }
    None
}

fn verify_request_auth(
    ctx: &McpContext,
    headers: &HeaderMap,
    query_token: Option<&str>,
    peer: SocketAddr,
    endpoint: &str,
    log_failure: bool,
) -> Result<AuthSource, Response> {
    if !ctx.auth_required {
        return Ok(AuthSource::NotRequired);
    }

    let expected = ctx.app.config.read().mcp_auth_token.trim().to_string();
    if !expected.is_empty() {
        if let Some(qtok) = query_token.map(str::trim).filter(|s| !s.is_empty()) {
            if constant_time_eq(qtok.as_bytes(), expected.as_bytes()) {
                return Ok(AuthSource::Query(qtok.to_string()));
            }
        }
        if let Some(htok) = extract_bearer_token(headers) {
            if constant_time_eq(htok.as_bytes(), expected.as_bytes()) {
                return Ok(AuthSource::BearerHeader);
            }
        }
    }

    if log_failure {
        let peer_ip = peer.ip().to_string();
        ctx.app.push_audit(
            "BLOCKED",
            format!("未授权访问 {endpoint}"),
            format!("来源 IP: {peer_ip}"),
            None,
            None,
            None,
            None,
            0,
            false,
            Some("局域网模式 Token 缺失或无效，已拒绝请求 (401)".to_string()),
        );
    }

    Err((
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "error": "未授权：局域网监听模式下请在 URL 附加 ?token=<token> 或在请求头携带 Authorization: Bearer <token>"
        })),
    )
        .into_response())
}

/// Start MCP server on configured bind_host:port (Streamable HTTP + Legacy SSE).
/// Non-loopback bind hosts automatically enforce token authentication.
pub async fn start_mcp_server(app: Arc<AppState>) -> Result<u16, String> {
    if app.mcp_running.load(Ordering::SeqCst) {
        return Ok(app
            .mcp_active_bind
            .read()
            .as_ref()
            .map(|(_, p, _)| *p)
            .unwrap_or_else(|| app.config.read().mcp_port));
    }

    let (bind_host, bind_ip, port, auth_required) = {
        let mut cfg = app.config.write();
        let ip = parse_bind_ip(&cfg.mcp_bind_host)?;
        let normalized_host = ip.to_string();
        let auth_req = !ip.is_loopback();
        let mut changed = false;

        if cfg.mcp_bind_host != normalized_host {
            cfg.mcp_bind_host = normalized_host.clone();
            changed = true;
        }
        if auth_req && cfg.mcp_auth_token.trim().is_empty() {
            cfg.mcp_auth_token = generate_auth_token();
            changed = true;
        }
        if changed {
            let _ = save_config(&cfg);
        }
        (normalized_host, ip, cfg.mcp_port, auth_req)
    };

    let addr = SocketAddr::new(bind_ip, port);
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("无法绑定 {bind_host}:{port}（端口可能被占用或该地址不可用）: {e}"))?;

    let (tx, rx) = oneshot::channel::<()>();
    *app.mcp_shutdown.lock() = Some(tx);
    *app.mcp_active_bind.write() = Some((bind_host.clone(), port, auth_required));
    app.mcp_running.store(true, Ordering::SeqCst);
    app.emit_state();

    let router = build_mcp_router(app.clone(), auth_required, bind_host, port);
    let app_for_task = app.clone();

    tokio::spawn(async move {
        let server = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async {
            let _ = rx.await;
        });
        let _ = server.await;
        app_for_task.mcp_running.store(false, Ordering::SeqCst);
        *app_for_task.mcp_active_bind.write() = None;
        *app_for_task.mcp_shutdown.lock() = None;
        app_for_task.emit_state();
    });

    Ok(port)
}

pub fn stop_mcp_server(app: &AppState) {
    if let Some(tx) = app.mcp_shutdown.lock().take() {
        let _ = tx.send(());
    }
    app.mcp_running.store(false, Ordering::SeqCst);
    *app.mcp_active_bind.write() = None;
    app.emit_state();
}

async fn handle_health(
    State(ctx): State<McpContext>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Json<Value> {
    let authorized = verify_request_auth(
        &ctx,
        &headers,
        query.token.as_deref(),
        peer,
        "/health",
        false,
    )
    .is_ok();

    if ctx.auth_required && !authorized {
        return Json(json!({
            "ok": true,
            "service": "WxPilot",
            "auth_required": true
        }));
    }

    Json(json!({
        "ok": true,
        "service": "WxPilot",
        "mcp_bind_host": ctx.bind_host,
        "mcp_port": ctx.bind_port,
        "auth_required": ctx.auth_required,
        "allow_control": ctx.app.is_control_allowed(),
        "emergency_stopped": ctx.app.is_emergency_stopped()
    }))
}

async fn handle_mcp_delete(
    State(ctx): State<McpContext>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Response {
    if let Err(resp) = verify_request_auth(
        &ctx,
        &headers,
        query.token.as_deref(),
        peer,
        "DELETE /mcp",
        true,
    ) {
        return resp;
    }
    StatusCode::OK.into_response()
}

async fn handle_streamable_http(
    State(ctx): State<McpContext>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(resp) = verify_request_auth(
        &ctx,
        &headers,
        query.token.as_deref(),
        peer,
        "POST /mcp",
        true,
    ) {
        return resp;
    }

    let incoming_session = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    // Support both single JSON-RPC request and batch arrays
    if let Some(arr) = payload.as_array() {
        let mut responses = Vec::new();
        for item in arr {
            if let Ok(req) = serde_json::from_value::<JsonRpcRequest>(item.clone()) {
                if let Some(resp) = dispatch_jsonrpc(&ctx, req).await {
                    responses.push(resp);
                }
            }
        }
        if responses.is_empty() {
            return StatusCode::ACCEPTED.into_response();
        }
        return (StatusCode::OK, Json(Value::Array(responses))).into_response();
    }

    let req = match serde_json::from_value::<JsonRpcRequest>(payload) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(jsonrpc_error(Value::Null, -32700, &format!("JSON-RPC 解析失败: {e}"))),
            )
                .into_response();
        }
    };

    let is_init = req.method == "initialize";
    let Some(resp) = dispatch_jsonrpc(&ctx, req).await else {
        return StatusCode::ACCEPTED.into_response();
    };

    let mut response = (StatusCode::OK, Json(resp)).into_response();
    let session_id = incoming_session.unwrap_or_else(|| {
        if is_init {
            Uuid::new_v4().to_string()
        } else {
            String::new()
        }
    });
    if !session_id.is_empty() {
        if let Ok(val) = HeaderValue::from_str(&session_id) {
            response.headers_mut().insert("mcp-session-id", val);
        }
    }
    response
}

async fn handle_legacy_sse(
    State(ctx): State<McpContext>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<TokenQuery>,
) -> Response {
    let auth_src = match verify_request_auth(
        &ctx,
        &headers,
        query.token.as_deref(),
        peer,
        "GET /sse",
        true,
    ) {
        Ok(src) => src,
        Err(resp) => return resp,
    };

    let session_id = Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::channel::<String>(64);
    ctx.sse_sessions.write().insert(session_id.clone(), tx);

    let endpoint_uri = match auth_src {
        AuthSource::Query(tok) => format!("/messages?sessionId={session_id}&token={tok}"),
        _ => format!("/messages?sessionId={session_id}"),
    };

    let endpoint_event = futures_util::stream::once(async move {
        Ok::<Event, Infallible>(Event::default().event("endpoint").data(endpoint_uri))
    });

    let msg_stream = ReceiverStream::new(rx)
        .map(|data| Ok::<Event, Infallible>(Event::default().event("message").data(data)));

    Sse::new(endpoint_event.chain(msg_stream))
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("ping"),
        )
        .into_response()
}

async fn handle_legacy_messages(
    State(ctx): State<McpContext>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<SseMessageQuery>,
    Json(payload): Json<Value>,
) -> Response {
    if let Err(resp) = verify_request_auth(
        &ctx,
        &headers,
        query.token.as_deref(),
        peer,
        "POST /messages",
        true,
    ) {
        return resp;
    }

    let sender = ctx.sse_sessions.read().get(&query.session_id).cloned();
    let Some(tx) = sender else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "无效或已过期的 SSE sessionId" })),
        )
            .into_response();
    };

    let req = match serde_json::from_value::<JsonRpcRequest>(payload) {
        Ok(r) => r,
        Err(e) => {
            let err = jsonrpc_error(Value::Null, -32700, &format!("JSON-RPC 解析失败: {e}"));
            let _ = tx.send(err.to_string()).await;
            return StatusCode::ACCEPTED.into_response();
        }
    };

    if let Some(resp) = dispatch_jsonrpc(&ctx, req).await {
        if tx.send(resp.to_string()).await.is_err() {
            ctx.sse_sessions.write().remove(&query.session_id);
        }
    }

    StatusCode::ACCEPTED.into_response()
}

async fn dispatch_jsonrpc(ctx: &McpContext, req: JsonRpcRequest) -> Option<Value> {
    let id = req.id.clone();
    match req.method.as_str() {
        "initialize" => {
            let requested = req
                .params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                DEFAULT_PROTOCOL_VERSION
            };
            Some(jsonrpc_ok(
                id.unwrap_or(Value::Null),
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "wxpilot",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ))
        }
        "notifications/initialized" | "notifications/cancelled" => None,
        "ping" => Some(jsonrpc_ok(id.unwrap_or(Value::Null), json!({}))),
        "tools/list" => Some(jsonrpc_ok(
            id.unwrap_or(Value::Null),
            json!({ "tools": tool_definitions() }),
        )),
        "tools/call" => {
            let name = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let exec = execute_tool(ctx, name, &args).await;
            Some(jsonrpc_ok(
                id.unwrap_or(Value::Null),
                json!({
                    "content": exec.content,
                    "isError": exec.is_error
                }),
            ))
        }
        other => id.map(|req_id| jsonrpc_error(req_id, -32601, &format!("未知方法: {other}"))),
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_ok_text(data: Value) -> ToolExecution {
    ToolExecution {
        content: vec![json!({
            "type": "text",
            "text": serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string())
        })],
        is_error: false,
    }
}

fn tool_err(message: impl Into<String>) -> ToolExecution {
    ToolExecution {
        content: vec![json!({
            "type": "text",
            "text": message.into()
        })],
        is_error: true,
    }
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "wxapp_status",
            "description": "获取 WxPilot 当前运行状态：锁定窗口（标题、客户区尺寸、DPI）、是否允许 AI 操控、是否处于急停状态及最近一次快照时间（只读）。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "wxapp_snapshot",
            "description": "实时截取当前锁定的微信小程序窗口，返回统一坐标系的 base64 图像与本地 WinRT OCR 坐标清单（只读）。注意：截图是页面内容、输入框文字与图标位置的权威视觉依据；ocr_items 仅为本地 WinRT 辅助坐标参考（对小字、浅灰文字和英数混排可能存在单字噪声），校验输入结果或核对细节务必以截图为准。支持 include_image=false 仅取 OCR 省 token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_image": {
                        "type": "boolean",
                        "description": "是否返回 base64 截图，默认 true"
                    },
                    "include_ocr": {
                        "type": "boolean",
                        "description": "是否执行 WinRT OCR 并返回文本坐标清单，默认 true"
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "wxapp_click",
            "description": "在锁定的小程序窗口内执行点击或双击。支持按快照图像像素坐标 (x, y)（推荐用于图标、返回箭头 <、关闭 ×、输入框及 OCR 识别不准的小字）或按 OCR 文字（text，含 ≥3 字容错模糊匹配）点击。返回中 dispatched 表示事件已发出，change_level (none/partial/major) 与 changed_regions (top/middle/bottom) 客观反映点击后的三段分区像素变化，遇到 none 或 partial 时建议结合 wxapp_snapshot 截图确认。必须填写 purpose。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "purpose": {
                        "type": "string",
                        "description": "必填：本次点击的明确操作意图（实时写入审计时间线）"
                    },
                    "text": {
                        "type": "string",
                        "description": "通过 OCR 匹配的目标文字（优先精确，其次子串，≥3 字自动启用单字容错模糊匹配；图标/返回箭头请改用 x, y）"
                    },
                    "occurrence": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "存在多个同名匹配项时指定第几个（从 1 开始，默认 1）"
                    },
                    "x": {
                        "type": "number",
                        "description": "快照图像像素坐标 X（与 wxapp_snapshot 返回图像/OCR 坐标 1:1 统一）"
                    },
                    "y": {
                        "type": "number",
                        "description": "快照图像像素坐标 Y（与 wxapp_snapshot 返回图像/OCR 坐标 1:1 统一）"
                    },
                    "double_click": {
                        "type": "boolean",
                        "description": "是否双击，默认 false"
                    },
                    "wait_ms": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 5000,
                        "description": "点击后等待画面稳定的毫秒数（用于前后像素差分检测），默认 250"
                    }
                },
                "required": ["purpose"],
                "additionalProperties": false
            }
        },
        {
            "name": "wxapp_input",
            "description": "向锁定的小程序窗口无痕粘贴文本（支持中文/符号，自动备份并还原用户剪贴板）。可选先通过 target_text 或 (x, y) 点击聚焦输入框。必须填写 purpose。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "purpose": {
                        "type": "string",
                        "description": "必填：本次输入的明确操作意图"
                    },
                    "text": {
                        "type": "string",
                        "description": "必填：待输入的文本内容"
                    },
                    "target_text": {
                        "type": "string",
                        "description": "可选：先按 OCR 文字点击聚焦目标输入框"
                    },
                    "x": {
                        "type": "number",
                        "description": "可选：先点击该快照图像像素坐标 X 聚焦输入框"
                    },
                    "y": {
                        "type": "number",
                        "description": "可选：先点击该快照图像像素坐标 Y 聚焦输入框"
                    },
                    "clear_first": {
                        "type": "boolean",
                        "description": "粘贴前是否 Ctrl+A + Backspace 清空原内容，默认 false"
                    },
                    "press_enter": {
                        "type": "boolean",
                        "description": "输入后是否按 Enter 提交，默认 false"
                    }
                },
                "required": ["purpose", "text"],
                "additionalProperties": false
            }
        },
        {
            "name": "wxapp_scroll",
            "description": "在锁定窗口内的指定坐标（默认窗口中心）滚动鼠标滚轮，用于列表翻页或下拉刷新。必须填写 purpose。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "purpose": {
                        "type": "string",
                        "description": "必填：本次滚动的明确操作意图"
                    },
                    "direction": {
                        "type": "string",
                        "enum": ["up", "down", "left", "right"],
                        "description": "滚动方向：up / down / left / right"
                    },
                    "steps": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "description": "滚动步数，默认 3"
                    },
                    "x": {
                        "type": "number",
                        "description": "可选：滚动点快照图像坐标 X，默认窗口中心"
                    },
                    "y": {
                        "type": "number",
                        "description": "可选：滚动点快照图像坐标 Y，默认窗口中心"
                    }
                },
                "required": ["purpose", "direction"],
                "additionalProperties": false
            }
        },
        {
            "name": "wxapp_key",
            "description": "向锁定窗口发送单个按键（如 Escape / Enter / Backspace / Tab / PageUp / PageDown 等）。必须填写 purpose。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "purpose": {
                        "type": "string",
                        "description": "必填：本次按键的明确操作意图"
                    },
                    "key": {
                        "type": "string",
                        "description": "按键名：Escape / Enter / Backspace / Tab / Space / PageUp / PageDown / Home / End / Delete / Up / Down / Left / Right / F1-F12"
                    }
                },
                "required": ["purpose", "key"],
                "additionalProperties": false
            }
        }
    ])
}

/// Core capture + OCR pipeline shared by UI manual snapshot and MCP `wxapp_snapshot` / text click.
pub fn take_snapshot_sync(
    app: &AppState,
    include_image: bool,
    include_ocr: bool,
) -> Result<SnapshotData, String> {
    let t0 = Instant::now();
    let hwnd = app
        .locked_hwnd
        .read()
        .ok_or_else(|| "尚未锁定目标窗口，请在 WxPilot 顶部选择一个小程序窗口并点击锁定".to_string())?;

    // Always encode JPEG for the desktop UI preview so the user sees live state;
    // MCP callers with include_image=false simply omit the image block from MCP response.
    let raw = capture_window_client(hwnd, true)?;

    let (ocr_language, ocr_warning, ocr_items) = if include_ocr {
        match run_ocr_on_bgra(
            &raw.raw_bgra,
            raw.phys_width,
            raw.phys_height,
            raw.img_width,
            raw.img_height,
            raw.scale,
        ) {
            Ok(res) => (Some(res.language), res.warning, res.items),
            Err(err) => (None, Some(err), Vec::new()),
        }
    } else {
        (None, None, Vec::new())
    };

    let elapsed_ms = t0.elapsed().as_millis() as u64;
    let snap = SnapshotData {
        id: Uuid::new_v4().to_string(),
        captured_at: Local::now().format("%H:%M:%S").to_string(),
        window_hwnd: raw.window.hwnd,
        window_title: raw.window.title,
        phys_width: raw.phys_width,
        phys_height: raw.phys_height,
        img_width: raw.img_width,
        img_height: raw.img_height,
        scale: raw.scale,
        dpi: raw.window.dpi,
        capture_method: raw.capture_method,
        mime_type: raw.mime_type,
        image_base64: raw.image_base64,
        ocr_language,
        ocr_warning,
        ocr_items,
        elapsed_ms,
    };

    let _ = include_image; // handled by caller response formatting
    app.set_last_snapshot(snap.clone());
    Ok(snap)
}

async fn execute_tool(ctx: &McpContext, name: &str, args: &Value) -> ToolExecution {
    let _guard = ctx.action_lock.lock().await;
    match name {
        "wxapp_status" => handle_tool_status(&ctx.app),
        "wxapp_snapshot" => handle_tool_snapshot(ctx.app.clone(), args).await,
        "wxapp_click" => handle_tool_click(ctx.app.clone(), args).await,
        "wxapp_input" => handle_tool_input(ctx.app.clone(), args).await,
        "wxapp_scroll" => handle_tool_scroll(ctx.app.clone(), args).await,
        "wxapp_key" => handle_tool_key(ctx.app.clone(), args).await,
        other => tool_err(format!("未知工具: {other}")),
    }
}

fn require_purpose(app: &AppState, tool_name: &str, args: &Value) -> Result<String, ToolExecution> {
    let purpose = args
        .get("purpose")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if purpose.is_empty() {
        let msg = format!("{tool_name} 缺少必填参数 purpose（操作意图说明），已拒绝执行");
        app.push_audit(
            "BLOCKED",
            tool_name.to_string(),
            "缺少必填 purpose".to_string(),
            None,
            None,
            None,
            None,
            0,
            false,
            Some(msg.clone()),
        );
        return Err(tool_err(msg));
    }
    Ok(purpose.to_string())
}

fn handle_tool_status(app: &AppState) -> ToolExecution {
    let status = app.runtime_status();
    let data = json!({
        "locked": status.locked_window.is_some(),
        "locked_hwnd": status.locked_hwnd,
        "window": status.locked_window.as_ref().map(|w| json!({
            "title": w.title,
            "process_name": w.process_name,
            "client_width": w.client_width,
            "client_height": w.client_height,
            "dpi": w.dpi,
        })),
        "window_error": status.locked_window_error,
        "allow_control": status.allow_control,
        "emergency_stopped": status.emergency_stopped,
        "active_hotkey": status.active_hotkey,
        "last_snapshot_at": status.last_snapshot_at
    });
    tool_ok_text(data)
}

async fn handle_tool_snapshot(app: Arc<AppState>, args: &Value) -> ToolExecution {
    let include_image = args
        .get("include_image")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let include_ocr = args
        .get("include_ocr")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let app_bg = app.clone();
    let res = tokio::task::spawn_blocking(move || {
        take_snapshot_sync(&app_bg, include_image, include_ocr)
    })
    .await;

    match res {
        Ok(Ok(snap)) => {
            app.push_audit(
                "SNAPSHOT",
                format!(
                    "{}×{} · {} 项文字",
                    snap.img_width,
                    snap.img_height,
                    snap.ocr_items.len()
                ),
                format!(
                    "MCP 快照（image={}, ocr={}）",
                    include_image, include_ocr
                ),
                None,
                None,
                Some(snap.img_width),
                Some(snap.img_height),
                snap.elapsed_ms,
                true,
                snap.ocr_warning.clone(),
            );

            let meta = json!({
                "window_title": snap.window_title,
                "captured_at": snap.captured_at,
                "img_width": snap.img_width,
                "img_height": snap.img_height,
                "phys_width": snap.phys_width,
                "phys_height": snap.phys_height,
                "scale": snap.scale,
                "dpi": snap.dpi,
                "capture_method": snap.capture_method,
                "coordinate_space": "image_pixels_1to1 (0..img_width, 0..img_height)",
                "ocr_note": "ocr_items 仅为本地 WinRT 辅助坐标参考（小字与英数混排可能有误差）；判断页面状态、输入框内容与图标位置请以截图为准",
                "ocr_language": snap.ocr_language,
                "ocr_warning": snap.ocr_warning,
                "ocr_count": snap.ocr_items.len(),
                "ocr_items": if include_ocr { json!(snap.ocr_items) } else { json!([]) },
                "elapsed_ms": snap.elapsed_ms
            });

            let mut content = Vec::new();
            if include_image && !snap.image_base64.is_empty() {
                content.push(json!({
                    "type": "image",
                    "data": snap.image_base64,
                    "mimeType": snap.mime_type
                }));
            }
            content.push(json!({
                "type": "text",
                "text": serde_json::to_string_pretty(&meta).unwrap_or_else(|_| meta.to_string())
            }));

            ToolExecution {
                content,
                is_error: false,
            }
        }
        Ok(Err(err)) => {
            app.push_audit(
                "BLOCKED",
                "wxapp_snapshot".to_string(),
                "快照失败".to_string(),
                None,
                None,
                None,
                None,
                0,
                false,
                Some(err.clone()),
            );
            tool_err(err)
        }
        Err(e) => tool_err(format!("快照任务异常: {e}")),
    }
}

async fn handle_tool_click(app: Arc<AppState>, args: &Value) -> ToolExecution {
    let purpose = match require_purpose(&app, "wxapp_click", args) {
        Ok(p) => p,
        Err(e) => return e,
    };

    let text_opt = args
        .get("text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let occurrence = args
        .get("occurrence")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as usize;
    let x_opt = args.get("x").and_then(|v| v.as_f64());
    let y_opt = args.get("y").and_then(|v| v.as_f64());
    let double_click = args
        .get("double_click")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let wait_ms = args
        .get("wait_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(250)
        .min(5000);

    if text_opt.is_none() && (x_opt.is_none() || y_opt.is_none()) {
        let msg = "wxapp_click 必须提供 text 或成对的 (x, y) 坐标".to_string();
        app.push_audit(
            "BLOCKED",
            "wxapp_click".to_string(),
            purpose,
            None,
            None,
            None,
            None,
            0,
            false,
            Some(msg.clone()),
        );
        return tool_err(msg);
    }

    let t0 = Instant::now();
    let app_bg = app.clone();
    let purpose_bg = purpose.clone();
    let text_opt_bg = text_opt.clone();

    let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let win = check_control_gate(&app_bg)?;
        let restore_cursor = app_bg.config.read().restore_cursor;

        let (target_x, target_y, label, match_info) = if let Some(ref query) = text_opt_bg {
            let snap = take_snapshot_sync(&app_bg, true, true)?;
            let matched = find_ocr_target(&snap.ocr_items, query, occurrence)?;
            (
                matched.x as f64,
                matched.y as f64,
                format!("\"{}\" ({}, {})", matched.matched_text, matched.x, matched.y),
                Some((matched.matched_text, matched.match_type)),
            )
        } else {
            let x = x_opt.unwrap();
            let y = y_opt.unwrap();
            (x, y, format!("({:.0}, {:.0})", x, y), None)
        };

        let (phys_x, phys_y, img_w, img_h) = resolve_client_phys(&win, target_x, target_y)?;
        let before_frame = capture_raw_bgra_only(win.hwnd).ok();

        let focused = click_client_phys(&win, phys_x, phys_y, double_click, restore_cursor)?;

        let ix = target_x.round() as i32;
        let iy = target_y.round() as i32;
        app_bg.set_last_click(ClickMarker {
            x: ix,
            y: iy,
            img_width: img_w,
            img_height: img_h,
            purpose: purpose_bg.clone(),
            label: label.clone(),
            timestamp: Local::now().format("%H:%M:%S").to_string(),
        });

        if wait_ms > 0 {
            std::thread::sleep(Duration::from_millis(wait_ms));
        }

        let diff_opt = match (before_frame, capture_raw_bgra_only(win.hwnd).ok()) {
            (Some((b_buf, bw, bh)), Some((a_buf, aw, ah))) if bw == aw && bh == ah => {
                Some(compute_screen_diff(&b_buf, &a_buf, bw, bh))
            }
            (Some(_), Some(_)) => Some(crate::capture::ScreenDiff {
                change_level: "major",
                change_percent: 100.0,
                changed_regions: vec!["top", "middle", "bottom"],
            }),
            _ => None,
        };

        let hint: Option<String> = if !focused {
            Some("目标窗口未能切入前台获焦，点击可能未送达页面，请确认窗口未被遮挡或重试".to_string())
        } else if let Some(ref d) = diff_opt {
            match d.change_level {
                "none" => Some(
                    "点击已发送但等待后画面无明显变化（0%），目标文字可能不可点击、响应区在关联图标上或页面加载较慢，建议改点图标坐标或调用 wxapp_snapshot 确认".to_string(),
                ),
                "partial" => Some(format!(
                    "仅局部区域变化（{}，{:.1}%），可能是局部控件响应、弹窗或轮播广告变动；若预期整页跳转请调用 wxapp_snapshot 确认",
                    if d.changed_regions.is_empty() {
                        "局部".to_string()
                    } else {
                        d.changed_regions.join("+")
                    },
                    d.change_percent
                )),
                _ => None,
            }
        } else {
            None
        };

        let elapsed_ms = t0.elapsed().as_millis() as u64;
        let audit_detail = if !focused {
            Some("警告：目标窗口未获焦".to_string())
        } else if let Some(ref d) = diff_opt {
            match d.change_level {
                "none" => Some("点击已发送，但画面无变化 (0.0%)".to_string()),
                "partial" => Some(format!(
                    "局部画面变化 ({}, {:.1}%)",
                    d.changed_regions.join("+"),
                    d.change_percent
                )),
                _ => None,
            }
        } else {
            None
        };

        app_bg.push_audit(
            "CLICK",
            if double_click {
                format!("双击 {label}")
            } else {
                label.clone()
            },
            purpose_bg,
            Some(ix),
            Some(iy),
            Some(img_w),
            Some(img_h),
            elapsed_ms,
            true,
            audit_detail,
        );

        Ok(json!({
            "dispatched": true,
            "ok": true,
            "action": if double_click { "double_click" } else { "click" },
            "x": ix,
            "y": iy,
            "img_width": img_w,
            "img_height": img_h,
            "matched_text": match_info.as_ref().map(|m| &m.0),
            "match_type": match_info.as_ref().map(|m| m.1),
            "foreground_focused": focused,
            "change_level": diff_opt.as_ref().map(|d| d.change_level),
            "change_percent": diff_opt.as_ref().map(|d| d.change_percent),
            "changed_regions": diff_opt.as_ref().map(|d| &d.changed_regions),
            "hint": hint,
            "wait_ms": wait_ms,
            "duration_ms": elapsed_ms
        }))
    })
    .await;

    match res {
        Ok(Ok(data)) => tool_ok_text(data),
        Ok(Err(err)) => {
            app.push_audit(
                "BLOCKED",
                text_opt
                    .map(|t| format!("点击 \"{t}\""))
                    .unwrap_or_else(|| {
                        format!(
                            "点击 ({:.0}, {:.0})",
                            x_opt.unwrap_or(0.0),
                            y_opt.unwrap_or(0.0)
                        )
                    }),
                purpose,
                x_opt.map(|v| v.round() as i32),
                y_opt.map(|v| v.round() as i32),
                None,
                None,
                t0.elapsed().as_millis() as u64,
                false,
                Some(err.clone()),
            );
            tool_err(err)
        }
        Err(e) => tool_err(format!("点击任务异常: {e}")),
    }
}

async fn handle_tool_input(app: Arc<AppState>, args: &Value) -> ToolExecution {
    let purpose = match require_purpose(&app, "wxapp_input", args) {
        Ok(p) => p,
        Err(e) => return e,
    };

    let text = match args.get("text").and_then(|v| v.as_str()) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => {
            let msg = "wxapp_input 缺少必填参数 text（待输入文本）".to_string();
            app.push_audit(
                "BLOCKED",
                "wxapp_input".to_string(),
                purpose,
                None,
                None,
                None,
                None,
                0,
                false,
                Some(msg.clone()),
            );
            return tool_err(msg);
        }
    };

    let target_text = args
        .get("target_text")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let x_opt = args.get("x").and_then(|v| v.as_f64());
    let y_opt = args.get("y").and_then(|v| v.as_f64());
    let clear_first = args
        .get("clear_first")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let press_enter = args
        .get("press_enter")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let t0 = Instant::now();
    let app_bg = app.clone();
    let purpose_bg = purpose.clone();
    let text_preview = preview_text(&text);

    let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let win = check_control_gate(&app_bg)?;
        let restore_cursor = app_bg.config.read().restore_cursor;
        let mut focus_coord: Option<(i32, i32, u32, u32)> = None;

        if let Some(ref query) = target_text {
            let snap = take_snapshot_sync(&app_bg, true, true)?;
            let matched = find_ocr_target(&snap.ocr_items, query, 1)?;
            let (px, py, iw, ih) = resolve_client_phys(&win, matched.x as f64, matched.y as f64)?;
            let _ = click_client_phys(&win, px, py, false, restore_cursor)?;
            focus_coord = Some((matched.x, matched.y, iw, ih));
            app_bg.set_last_click(ClickMarker {
                x: matched.x,
                y: matched.y,
                img_width: iw,
                img_height: ih,
                purpose: purpose_bg.clone(),
                label: format!("聚焦 \"{}\"", matched.matched_text),
                timestamp: Local::now().format("%H:%M:%S").to_string(),
            });
            std::thread::sleep(Duration::from_millis(80));
        } else if let (Some(x), Some(y)) = (x_opt, y_opt) {
            let (px, py, iw, ih) = resolve_client_phys(&win, x, y)?;
            let _ = click_client_phys(&win, px, py, false, restore_cursor)?;
            let ix = x.round() as i32;
            let iy = y.round() as i32;
            focus_coord = Some((ix, iy, iw, ih));
            app_bg.set_last_click(ClickMarker {
                x: ix,
                y: iy,
                img_width: iw,
                img_height: ih,
                purpose: purpose_bg.clone(),
                label: format!("聚焦 ({ix}, {iy})"),
                timestamp: Local::now().format("%H:%M:%S").to_string(),
            });
            std::thread::sleep(Duration::from_millis(80));
        }

        input_text_stealth(&win, &text, clear_first, press_enter)?;
        let elapsed_ms = t0.elapsed().as_millis() as u64;

        app_bg.push_audit(
            "INPUT",
            format!("输入 \"{text_preview}\""),
            purpose_bg,
            focus_coord.map(|c| c.0),
            focus_coord.map(|c| c.1),
            focus_coord.map(|c| c.2),
            focus_coord.map(|c| c.3),
            elapsed_ms,
            true,
            None,
        );

        Ok(json!({
            "ok": true,
            "chars": text.chars().count(),
            "focused": focus_coord.map(|(x, y, _, _)| json!({"x": x, "y": y})),
            "clear_first": clear_first,
            "press_enter": press_enter,
            "duration_ms": elapsed_ms
        }))
    })
    .await;

    match res {
        Ok(Ok(data)) => tool_ok_text(data),
        Ok(Err(err)) => {
            app.push_audit(
                "BLOCKED",
                "wxapp_input".to_string(),
                purpose,
                None,
                None,
                None,
                None,
                t0.elapsed().as_millis() as u64,
                false,
                Some(err.clone()),
            );
            tool_err(err)
        }
        Err(e) => tool_err(format!("输入任务异常: {e}")),
    }
}

async fn handle_tool_scroll(app: Arc<AppState>, args: &Value) -> ToolExecution {
    let purpose = match require_purpose(&app, "wxapp_scroll", args) {
        Ok(p) => p,
        Err(e) => return e,
    };

    let direction = match args.get("direction").and_then(|v| v.as_str()) {
        Some(d) => d.to_string(),
        None => {
            let msg = "wxapp_scroll 缺少必填参数 direction (up/down/left/right)".to_string();
            app.push_audit(
                "BLOCKED",
                "wxapp_scroll".to_string(),
                purpose,
                None,
                None,
                None,
                None,
                0,
                false,
                Some(msg.clone()),
            );
            return tool_err(msg);
        }
    };
    let steps = args.get("steps").and_then(|v| v.as_u64()).unwrap_or(3) as u32;
    let x_opt = args.get("x").and_then(|v| v.as_f64());
    let y_opt = args.get("y").and_then(|v| v.as_f64());

    let t0 = Instant::now();
    let app_bg = app.clone();
    let purpose_bg = purpose.clone();
    let dir_bg = direction.clone();

    let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let win = check_control_gate(&app_bg)?;
        let restore_cursor = app_bg.config.read().restore_cursor;

        let (img_w, img_h, _) =
            crate::capture::compute_unified_dims(win.client_width as u32, win.client_height as u32);
        let tx = x_opt.unwrap_or(img_w as f64 / 2.0);
        let ty = y_opt.unwrap_or(img_h as f64 / 2.0);

        let (px, py, iw, ih) = resolve_client_phys(&win, tx, ty)?;
        scroll_client_phys(&win, px, py, &dir_bg, steps, restore_cursor)?;

        let elapsed_ms = t0.elapsed().as_millis() as u64;
        let ix = tx.round() as i32;
        let iy = ty.round() as i32;

        app_bg.push_audit(
            "SCROLL",
            format!("{dir_bg} × {steps} ({ix}, {iy})"),
            purpose_bg,
            Some(ix),
            Some(iy),
            Some(iw),
            Some(ih),
            elapsed_ms,
            true,
            None,
        );

        Ok(json!({
            "ok": true,
            "direction": dir_bg,
            "steps": steps.clamp(1, 20),
            "x": ix,
            "y": iy,
            "duration_ms": elapsed_ms
        }))
    })
    .await;

    match res {
        Ok(Ok(data)) => tool_ok_text(data),
        Ok(Err(err)) => {
            app.push_audit(
                "BLOCKED",
                format!("滚动 {direction}"),
                purpose,
                None,
                None,
                None,
                None,
                t0.elapsed().as_millis() as u64,
                false,
                Some(err.clone()),
            );
            tool_err(err)
        }
        Err(e) => tool_err(format!("滚动任务异常: {e}")),
    }
}

async fn handle_tool_key(app: Arc<AppState>, args: &Value) -> ToolExecution {
    let purpose = match require_purpose(&app, "wxapp_key", args) {
        Ok(p) => p,
        Err(e) => return e,
    };

    let key = match args.get("key").and_then(|v| v.as_str()).map(str::trim) {
        Some(k) if !k.is_empty() => k.to_string(),
        _ => {
            let msg = "wxapp_key 缺少必填参数 key".to_string();
            app.push_audit(
                "BLOCKED",
                "wxapp_key".to_string(),
                purpose,
                None,
                None,
                None,
                None,
                0,
                false,
                Some(msg.clone()),
            );
            return tool_err(msg);
        }
    };

    let t0 = Instant::now();
    let app_bg = app.clone();
    let purpose_bg = purpose.clone();
    let key_bg = key.clone();

    let res = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        let win = check_control_gate(&app_bg)?;
        send_named_key(&win, &key_bg)?;
        let elapsed_ms = t0.elapsed().as_millis() as u64;

        app_bg.push_audit(
            "KEY",
            format!("按键 {key_bg}"),
            purpose_bg,
            None,
            None,
            None,
            None,
            elapsed_ms,
            true,
            None,
        );

        Ok(json!({
            "ok": true,
            "key": key_bg,
            "duration_ms": elapsed_ms
        }))
    })
    .await;

    match res {
        Ok(Ok(data)) => tool_ok_text(data),
        Ok(Err(err)) => {
            app.push_audit(
                "BLOCKED",
                format!("按键 {key}"),
                purpose,
                None,
                None,
                None,
                None,
                t0.elapsed().as_millis() as u64,
                false,
                Some(err.clone()),
            );
            tool_err(err)
        }
        Err(e) => tool_err(format!("按键任务异常: {e}")),
    }
}

fn preview_text(s: &str) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(24).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;

    async fn spawn_test_server_with_auth(
        auth_required: bool,
        token: &str,
    ) -> (SocketAddr, Arc<AppState>) {
        let mut cfg = AppConfig::default();
        if auth_required {
            cfg.mcp_bind_host = "0.0.0.0".to_string();
            cfg.mcp_auth_token = token.to_string();
        }
        let app = Arc::new(AppState::with_config(cfg));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = build_mcp_router(
            app.clone(),
            auth_required,
            if auth_required {
                "0.0.0.0".to_string()
            } else {
                "127.0.0.1".to_string()
            },
            addr.port(),
        );
        tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        (addr, app)
    }

    async fn spawn_test_server() -> (SocketAddr, Arc<AppState>) {
        spawn_test_server_with_auth(false, "").await
    }

    async fn http_post_json_with_headers(
        addr: SocketAddr,
        path: &str,
        extra_headers: &str,
        body: &Value,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let payload = body.to_string();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            payload.len(),
            payload
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let (head, body_part) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, body_part.to_string())
    }

    async fn http_post_json(addr: SocketAddr, path: &str, body: &Value) -> (u16, String) {
        http_post_json_with_headers(addr, path, "", body).await
    }

    #[tokio::test]
    async fn lan_mode_enforces_token_via_query_and_bearer_and_sse() {
        let secret = "0123456789abcdef0123456789abcdef";
        let (addr, app) = spawn_test_server_with_auth(true, secret).await;
        let init_req = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});

        // 1. Missing token -> 401 + BLOCKED audit entry
        let (status, _) = http_post_json(addr, "/mcp", &init_req).await;
        assert_eq!(status, 401);
        assert!(app
            .audit_log
            .read()
            .front()
            .map(|e| e.action == "BLOCKED" && e.purpose.contains("127.0.0.1"))
            .unwrap_or(false));

        // 2. Wrong token -> 401
        let (status, _) = http_post_json(addr, "/mcp?token=wrongtoken12345", &init_req).await;
        assert_eq!(status, 401);

        // 3. Valid ?token= query param -> 200
        let (status, body) =
            http_post_json(addr, &format!("/mcp?token={secret}"), &init_req).await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["serverInfo"]["name"], "wxpilot");

        // 4. Valid Authorization: Bearer header -> 200
        let (status, _) = http_post_json_with_headers(
            addr,
            "/mcp",
            &format!("Authorization: Bearer {secret}\r\n"),
            &init_req,
        )
        .await;
        assert_eq!(status, 200);

        // 5. Legacy SSE without token -> 401
        let mut bad_sse = TcpStream::connect(addr).await.unwrap();
        bad_sse
            .write_all(b"GET /sse HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut raw = String::new();
        bad_sse.read_to_string(&mut raw).await.unwrap();
        assert!(raw.starts_with("HTTP/1.1 401"));

        // 6. Legacy SSE with ?token= returns endpoint URL with &token= and completes roundtrip
        let mut sse_stream = TcpStream::connect(addr).await.unwrap();
        sse_stream
            .write_all(
                format!(
                    "GET /sse?token={secret} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();

        let mut reader = BufReader::new(sse_stream);
        let mut endpoint_path = String::new();
        let mut line = String::new();
        for _ in 0..30 {
            line.clear();
            let n = reader.read_line(&mut line).await.unwrap();
            if n == 0 {
                break;
            }
            if let Some(rest) = line.strip_prefix("data: ") {
                if rest.trim().starts_with("/messages?sessionId=") {
                    endpoint_path = rest.trim().to_string();
                    break;
                }
            }
        }
        assert!(endpoint_path.contains(&format!("&token={secret}")));

        let (status, _) = http_post_json(
            addr,
            &endpoint_path,
            &json!({
                "jsonrpc": "2.0",
                "id": 77,
                "method": "tools/call",
                "params": { "name": "wxapp_status", "arguments": {} }
            }),
        )
        .await;
        assert_eq!(status, 202);
    }

    #[tokio::test]
    async fn streamable_http_lists_6_tools_and_enforces_purpose_and_readonly() {
        let (addr, app) = spawn_test_server().await;

        // 1. initialize
        let (status, body) = http_post_json(
            addr,
            "/mcp",
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["serverInfo"]["name"], "wxpilot");

        // 2. tools/list -> exactly 6 tools
        let (status, body) = http_post_json(
            addr,
            "/mcp",
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["tools"].as_array().unwrap().len(), 6);

        // 3. wxapp_click missing purpose -> blocked + audit entry
        let (_, body) = http_post_json(
            addr,
            "/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "wxapp_click", "arguments": { "x": 100, "y": 100 } }
            }),
        )
        .await;
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], true);
        assert!(v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("purpose"));

        // 4. wxapp_click in read-only mode -> blocked
        let (_, body) = http_post_json(
            addr,
            "/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "wxapp_click", "arguments": { "purpose": "点击订单", "x": 100, "y": 100 } }
            }),
        )
        .await;
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], true);
        assert!(v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("只读"));

        // 5. Emergency stop -> blocked with emergency error
        app.trigger_emergency_stop("F9");
        let (_, body) = http_post_json(
            addr,
            "/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "wxapp_key", "arguments": { "purpose": "返回上页", "key": "Escape" } }
            }),
        )
        .await;
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], true);
        assert!(v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("急停"));

        // Audit trail recorded all blocked & emergency actions
        assert!(app.audit_log.read().len() >= 4);
    }

    #[tokio::test]
    async fn legacy_sse_transport_roundtrip_works() {
        let (addr, _app) = spawn_test_server().await;
        let mut sse_stream = TcpStream::connect(addr).await.unwrap();
        sse_stream
            .write_all(b"GET /sse HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n")
            .await
            .unwrap();

        let mut reader = BufReader::new(sse_stream);
        let mut endpoint_path = String::new();
        let mut line = String::new();
        for _ in 0..30 {
            line.clear();
            let n = reader.read_line(&mut line).await.unwrap();
            if n == 0 {
                break;
            }
            if let Some(rest) = line.strip_prefix("data: ") {
                if rest.trim().starts_with("/messages?sessionId=") {
                    endpoint_path = rest.trim().to_string();
                    break;
                }
            }
        }
        assert!(endpoint_path.starts_with("/messages?sessionId="));

        // Send wxapp_status over POST /messages?sessionId=...
        let (status, _) = http_post_json(
            addr,
            &endpoint_path,
            &json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "tools/call",
                "params": { "name": "wxapp_status", "arguments": {} }
            }),
        )
        .await;
        assert_eq!(status, 202);

        // Read SSE message response
        let mut found_reply = false;
        for _ in 0..30 {
            line.clear();
            let n = reader.read_line(&mut line).await.unwrap();
            if n == 0 {
                break;
            }
            if let Some(rest) = line.strip_prefix("data: ") {
                if let Ok(v) = serde_json::from_str::<Value>(rest.trim()) {
                    if v["id"] == 99 {
                        assert_eq!(v["result"]["isError"], false);
                        found_reply = true;
                        break;
                    }
                }
            }
        }
        assert!(found_reply, "expected JSON-RPC reply on SSE stream");
    }

    /// Live read-only smoke test against a real open WeChat Mini Program window.
    /// Run with: cargo test --lib live_miniapp_snapshot_via_mcp -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn live_miniapp_snapshot_via_mcp() {
        let wins = crate::window::list_windows(false);
        assert!(
            !wins.is_empty(),
            "No visible WeChatAppEx.exe Mini Program window found"
        );
        let target = &wins[0];
        println!(
            "Live target: title='{}' proc={} cli={}x{} dpi={}",
            target.title, target.process_name, target.client_width, target.client_height, target.dpi
        );

        let (addr, app) = spawn_test_server().await;
        *app.locked_hwnd.write() = Some(target.hwnd);

        // 1. wxapp_status
        let (status, body) = http_post_json(
            addr,
            "/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "tools/call",
                "params": { "name": "wxapp_status", "arguments": {} }
            }),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], false);
        println!("wxapp_status: {}", v["result"]["content"][0]["text"].as_str().unwrap());

        // 2. wxapp_snapshot (image + WinRT OCR)
        let (status, body) = http_post_json(
            addr,
            "/mcp",
            &json!({
                "jsonrpc": "2.0",
                "id": 11,
                "method": "tools/call",
                "params": {
                    "name": "wxapp_snapshot",
                    "arguments": { "include_image": true, "include_ocr": true }
                }
            }),
        )
        .await;
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], false);
        let content = v["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "image");
        let b64_len = content[0]["data"].as_str().unwrap().len();
        assert!(b64_len > 2000, "expected valid JPEG base64, got len={b64_len}");
        let meta: Value = serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
        let ocr_count = meta["ocr_count"].as_u64().unwrap();
        assert!(ocr_count > 0, "expected OCR items on live Mini Program");
        println!(
            "wxapp_snapshot OK: method={} {}x{} jpeg_b64={} bytes ocr_lang={} ocr_count={} elapsed={}ms",
            meta["capture_method"].as_str().unwrap_or(""),
            meta["img_width"],
            meta["img_height"],
            b64_len,
            meta["ocr_language"].as_str().unwrap_or(""),
            ocr_count,
            meta["elapsed_ms"]
        );
        for item in meta["ocr_items"].as_array().unwrap().iter().take(10) {
            println!(
                "  #{} '{}' @ ({}, {}) norm={:?}",
                item["id"],
                item["text"].as_str().unwrap_or(""),
                item["x"],
                item["y"],
                item["norm"]
            );
        }

        // 3. Relay health check
        let relay = crate::relay_check::check_relay_health(8083);
        println!(
            "relay_check: reachable={} sys_proxy_enabled={} ca_installed={}",
            relay.proxy_reachable, relay.system_proxy_enabled, relay.relay_ca_installed
        );
    }
}
