<div align="center">
  <img src="src-tauri/icons/128x128.png" width="76" height="76" alt="WxPilot Logo" />
  <h1>WxPilot</h1>
  <p><strong>轻量级 Windows PC 微信小程序观察与安全交互 MCP 工具</strong></p>
  <p>
    零进程注入 · 单窗口硬锁定 · 默认只读 + F9 急停 · 强制意图溯源 · 纯内存无痕运行
  </p>
</div>

---

**WxPilot** 是一款面向授权安全测试、功能复测与自动化探索场景的轻量级 Windows 桌面工具。它通过内置本地 MCP 服务，将 PC 版微信小程序（`WeChatAppEx.exe`）的界面观察（高分屏截屏 + Windows 原生 WinRT OCR）与安全键鼠交互能力暴露给 AI Agent，可与本地抓包 MCP 工具（如 **Relay**）形成「前端操作 + 后端流量观察/重放」的解耦闭环。

## 界面预览

单页极简布局：顶部紧凑工具栏负责窗口锁定、MCP 启停、权限切换、急停与 Relay 联动体检；左栏实时展示统一坐标系截图与 OCR/准星 SVG 叠加层；右栏实时记录 AI 每一次操作的意图（`purpose`）、目标与耗时。

![WxPilot 主界面预览](docs/images/wxpilot-main.png)

## 核心设计原则

- **零进程注入**：不 Hook 目标进程、不读写目标进程内存、不修改客户端文件、不强开 DevTools。全部能力基于标准 Windows 桌面窗口、截图（`PrintWindow` / `BitBlt`）、WinRT OCR 与输入 API 实现，天然兼容微信 3.x / 4.x。
- **单窗口硬锁定**：AI 只能截取和操作用户手动锁定的单个目标窗口（MCP 不暴露切窗权限），每次操作前实时校验窗口句柄、可见性、非最小化及客户区坐标边界。
- **默认只读 + 急停熔断**：默认仅放行只读截图与 OCR，需用户手动切换「允许 AI 操控」后才允许点击/输入/滚动/按键；支持界面按钮与全局热键（默认 `F9`，冲突时自动回退 `Ctrl+Shift+F9`）瞬间熔断。
- **强制意图溯源 (`purpose`)**：所有操控类 MCP 工具必须提供 `purpose` 参数，实时展示在审计时间线中；缺失 `purpose`、处于只读模式或已急停时直接拒绝执行并记录 `BLOCKED`。
- **纯内存、零磁盘垃圾**：截图缓存与操作审计（环形缓冲上限 500 条）完全驻留内存，退出即清；本地仅持久化轻量配置文件 `%APPDATA%\WxPilot\config.json`。
- **严格边界解耦**：WxPilot 仅负责前端界面观察与键鼠驱动，不涉及流量代理、抓包或业务加解密。

## 内置 MCP 服务

- 默认仅绑定本机 `127.0.0.1`（默认端口 `18084`），应用启动时默认不开启监听（可在设置中按需勾选「启动时自动开启 MCP（保持只读）」）。
- **支持局域网跨机访问**：当 AI Agent 运行在局域网其他机器（如 Linux / macOS 开发机、虚拟机或容器）时，可在右上角「设置」中将 MCP 监听范围切换为 **局域网 (`0.0.0.0`)** 或 **指定网卡 IP**。非本机监听模式会自动强制启用 32 位随机 Token 鉴权，支持 URL 参数 `?token=<token>`（及 `Authorization: Bearer <token>` 请求头），未授权访问将返回 `401` 并把来源 IP 记入审计时间线。
- 同时支持 **Streamable HTTP** 与 **Legacy SSE** 双协议，点击顶部 MCP 胶囊右侧复制按钮即可一键复制客户端配置（局域网模式下自动填入探测到的本机局域网 IP 与 `?token=...` 参数）：

```json
{
  "mcpServers": {
    "wxpilot": {
      "url": "http://127.0.0.1:18084/mcp"
    }
  }
}
```

<details>
<summary>局域网跨机连接 & Legacy SSE 客户端配置示例</summary>

局域网 Streamable HTTP（从弹窗一键复制会自动填入本机局域网 IP 与随机 Token）：

```json
{
  "mcpServers": {
    "wxpilot": {
      "url": "http://192.168.1.25:18084/mcp?token=<你的Token>"
    }
  }
}
```

Legacy SSE（兼容旧版 MCP 客户端；局域网模式下同样在 URL 末尾附带 `?token=<你的Token>`）：

```json
{
  "mcpServers": {
    "wxpilot": {
      "type": "sse",
      "url": "http://127.0.0.1:18084/sse"
    }
  }
}
```

> 局域网其他机器连接不通时，请在运行 WxPilot 的 Windows 主机上允许该入站端口通过防火墙（管理员 PowerShell）：
> `New-NetFirewallRule -DisplayName "WxPilot MCP" -Direction Inbound -Protocol TCP -LocalPort 18084 -Action Allow`

</details>

### 暴露的 6 个 MCP 工具

| 工具名 | 权限 | 核心参数 | 说明 |
| --- | --- | --- | --- |
| `wxapp_status` | 只读 | 无 | 返回锁定窗口（标题、客户区尺寸、DPI）、操控权限、急停状态与最近快照时间 |
| `wxapp_snapshot` | 只读 | `include_image?`, `include_ocr?` | 实时截取锁定窗口，返回 1:1 统一坐标系 base64 图像与 WinRT OCR 坐标清单（`include_image: false` 可仅取 OCR 省 token） |
| `wxapp_click` | 操控 | `purpose` (**必填**), `text?`, `occurrence?`, `x?`, `y?`, `double_click?`, `wait_ms?` | 支持 `(x, y)` 像素坐标或 OCR 文字点击（≥3 字自动支持单字容错模糊匹配），返回点击前后三段分区像素差分（`none` / `partial` / `major`）避免假成功 |
| `wxapp_input` | 操控 | `purpose` (**必填**), `text` (**必填**), `target_text?`, `x?`, `y?`, `clear_first?`, `press_enter?` | 可选先点击聚焦，再通过无痕剪贴板（自动备份与还原）粘贴输入中文/符号 |
| `wxapp_scroll` | 操控 | `purpose` (**必填**), `direction`, `steps?`, `x?`, `y?` | 在指定坐标或窗口中心滚动（`up` / `down` / `left` / `right`） |
| `wxapp_key` | 操控 | `purpose` (**必填**), `key` (**必填**) | 向锁定窗口发送单个按键（`Escape` / `Enter` / `Backspace` / `Tab` / `PageUp` / `PageDown` 等） |

> **使用提示**：`wxapp_snapshot` 返回的截图是页面状态、输入框内容与图标按钮的视觉依据；本地 WinRT OCR 主要用于辅助坐标定位，纯图标、返回箭头（`<`）与小字输入框推荐直接看图使用 `(x, y)` 坐标交互。

## 与 Relay 联动工作流

WxPilot 与本地抓包工具 **Relay** 零代码耦合，运行时可按以下步骤快速建立「前端点控 + 后端看包/复测」双 MCP 闭环：

### 1. 配置微信网络代理指向 Relay
打开 **Relay** 启动代理监听（默认 `127.0.0.1:8083`）并信任根证书；在 PC 微信的「网络代理设置」中将代理指向 `127.0.0.1:8083`（也可用系统代理或按进程分流代理 `WeChatAppEx.exe`）：

<p align="center">
  <img src="docs/images/wechat-proxy.png" width="300" alt="PC 微信网络代理设置示例" />
</p>

> 可点击 WxPilot 顶部右侧的 **Relay 联动体检** 状态灯，一键核对 `127.0.0.1:8083` 可达性、系统代理与当前用户根证书库状态。

### 2. 在 AI 客户端同时挂载两个本地 MCP
在支持 MCP 的 AI 客户端中分别添加 `relay`（`http://127.0.0.1:18083/mcp`）与 `WxPilot`（`http://127.0.0.1:18084/mcp`）：

![AI 客户端接入 Relay 与 WxPilot MCP](docs/images/agent-mcp.png)

### 3. 锁定小程序并开展联调测试
在 WxPilot 中锁定目标微信小程序窗口、开启 MCP 并按需打开「允许 AI 操控」。AI 即可交替调用 WxPilot 浏览页面/输入触发请求，并在 Relay 中实时查看、过滤和复测对应业务接口（随时可按 `F9` 一键急停）：

![WxPilot 与 Relay 联动抓包效果](docs/images/relay-integration.png)

## 本地开发与构建

前置环境：Windows 10 / 11（已安装 WebView2 Runtime 与简体中文 OCR 语言包）、Rust 1.85+、Node 22+、pnpm 11+。

```bash
# 安装前端依赖
pnpm install

# 前端类型检查与生产构建
pnpm build

# 运行 Rust 单元与 MCP 协议测试（Streamable HTTP & Legacy SSE）
cargo test --manifest-path src-tauri/Cargo.toml --lib

# 构建内嵌前端资源的便携单文件 WxPilot.exe
pnpm build && cargo build --release --features custom-protocol --manifest-path src-tauri/Cargo.toml
```

- 仓库内置 GitHub Actions（[`.github/workflows/release.yml`](.github/workflows/release.yml)），推送 `v*` 标签或手动触发即可使用 MSVC 自动构建便携单文件 `WxPilot.exe`。
- 使用 `x86_64-pc-windows-gnu` 工具链本地构建时，可设置环境变量 `RUSTFLAGS="-C link-self-contained=yes"`。

## 合规说明

本项目仅用于经明确授权的安全测试、功能复测与个人效率自动化场景。使用者应严格遵守相关法律法规及目标平台服务条款，不得用于未经授权的访问、批量自动化滥用或任何违规用途。
