use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{IpAddr, ToSocketAddrs, UdpSocket};
use std::path::PathBuf;
use uuid::Uuid;

pub const DEFAULT_BIND_HOST: &str = "127.0.0.1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mcp_bind_host: String,
    pub mcp_port: u16,
    pub mcp_auth_token: String,
    pub relay_port: u16,
    pub restore_cursor: bool,
    pub show_all_windows: bool,
    pub auto_start_mcp: bool,
    pub theme: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mcp_bind_host: DEFAULT_BIND_HOST.to_string(),
            mcp_port: 18084,
            mcp_auth_token: String::new(),
            relay_port: 8083,
            restore_cursor: true,
            show_all_windows: false,
            auto_start_mcp: false,
            theme: "system".to_string(),
        }
    }
}

pub fn parse_bind_ip(host: &str) -> Result<IpAddr, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return Err("MCP 监听地址不能为空（如 127.0.0.1 或 0.0.0.0）".to_string());
    }
    trimmed
        .parse::<IpAddr>()
        .map_err(|_| format!("无效的监听 IP 地址「{trimmed}」，请输入合法 IPv4/IPv6（如 127.0.0.1 或 0.0.0.0）"))
}

pub fn is_loopback_host(host: &str) -> bool {
    parse_bind_ip(host).map(|ip| ip.is_loopback()).unwrap_or(true)
}

pub fn generate_auth_token() -> String {
    Uuid::new_v4().simple().to_string()
}

pub fn validate_auth_token(token: &str) -> Result<(), String> {
    let t = token.trim();
    if t.len() < 8 || t.len() > 128 {
        return Err("局域网访问 Token 长度需在 8–128 个字符之间".to_string());
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("Token 仅支持字母、数字及 - _ .（确保可安全拼接到 URL ?token= 参数）".to_string());
    }
    Ok(())
}

/// Detect local non-loopback IPv4 addresses on this machine (primary outbound NIC first).
pub fn detect_lan_ips() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();

    // 1. Probe primary outbound interface via UDP connect (sends no actual packets).
    for probe in ["1.1.1.1:80", "192.168.1.1:80", "10.0.0.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(probe).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let IpAddr::V4(v4) = local.ip() {
                        if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() {
                            let s = v4.to_string();
                            if !ips.contains(&s) {
                                ips.push(s);
                            }
                            break;
                        }
                    }
                }
            }
        }
    }

    // 2. Enumerate additional local IPv4 addresses bound to this host name.
    if let Ok(host) = std::env::var("COMPUTERNAME") {
        let host = host.trim();
        if !host.is_empty() {
            if let Ok(addrs) = format!("{host}:0").to_socket_addrs() {
                for sa in addrs {
                    if let IpAddr::V4(v4) = sa.ip() {
                        if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() {
                            let s = v4.to_string();
                            if !ips.contains(&s) {
                                ips.push(s);
                            }
                        }
                    }
                }
            }
        }
    }

    ips
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    base.join("WxPilot").join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<AppConfig>(&text).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("写入配置文件失败: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_spec() {
        let cfg = AppConfig::default();
        assert_eq!(cfg.mcp_bind_host, "127.0.0.1");
        assert_eq!(cfg.mcp_port, 18084);
        assert!(cfg.mcp_auth_token.is_empty());
        assert_eq!(cfg.relay_port, 8083);
        assert!(cfg.restore_cursor);
        assert!(!cfg.show_all_windows);
        assert!(!cfg.auto_start_mcp);
        assert_eq!(cfg.theme, "system");
    }

    #[test]
    fn partial_json_uses_defaults() {
        let cfg: AppConfig = serde_json::from_str(r#"{"mcp_port": 19000}"#).unwrap();
        assert_eq!(cfg.mcp_bind_host, "127.0.0.1");
        assert_eq!(cfg.mcp_port, 19000);
        assert!(cfg.mcp_auth_token.is_empty());
        assert_eq!(cfg.relay_port, 8083);
        assert!(cfg.restore_cursor);
    }

    #[test]
    fn bind_host_and_token_validation_work() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("::1"));
        assert!(!is_loopback_host("0.0.0.0"));
        assert!(!is_loopback_host("192.168.1.25"));
        assert!(parse_bind_ip("not-an-ip").is_err());

        let tok = generate_auth_token();
        assert_eq!(tok.len(), 32);
        assert!(validate_auth_token(&tok).is_ok());
        assert!(validate_auth_token("short").is_err());
        assert!(validate_auth_token("bad token&x=1").is_err());
    }
}
