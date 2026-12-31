use serde::{Deserialize, Serialize};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs, UdpSocket};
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

/// Returns true if an IPv4 address is unusable as a LAN address
/// (loopback, unspecified, APIPA 169.254/16, or proxy TUN / RFC 2544 benchmark 198.18/15).
fn is_unusable_lan_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_benchmark_or_tun = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    v4.is_loopback()
        || v4.is_unspecified()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || is_benchmark_or_tun
}

/// Rank IPv4 candidates so physical LAN NICs (e.g. 192.168.31.25) come first
/// and virtual host-only/WSL switch gateways (e.g. 172.29.112.1) are demoted.
fn lan_ip_rank(v4: Ipv4Addr, is_primary: bool) -> (u8, u8) {
    let o = v4.octets();
    let is_virtual_gw = o[3] == 1;
    let tier = if o[0] == 192 && o[1] == 168 && !is_virtual_gw {
        0 // Classic Wi-Fi / Ethernet LAN host
    } else if o[0] == 10 && !is_virtual_gw {
        1 // Private 10/8 LAN host
    } else if o[0] == 172 && (16..=31).contains(&o[1]) && !is_virtual_gw {
        2 // Private 172.16/12 LAN host
    } else if o[0] == 100 && (64..=127).contains(&o[1]) {
        3 // Tailscale / CGNAT mesh VPN
    } else if !is_virtual_gw {
        4 // Other routable host IP
    } else {
        5 // Likely WSL / Hyper-V / VMware virtual adapter (*.1)
    };
    (tier, if is_primary { 0 } else { 1 })
}

fn filter_and_sort_lan_ips(candidates: Vec<(Ipv4Addr, bool)>) -> Vec<String> {
    let mut dedup: Vec<(Ipv4Addr, bool)> = Vec::new();
    for (ip, primary) in candidates {
        if is_unusable_lan_v4(ip) {
            continue;
        }
        if let Some(existing) = dedup.iter_mut().find(|(e, _)| *e == ip) {
            existing.1 |= primary;
        } else {
            dedup.push((ip, primary));
        }
    }
    dedup.sort_by_key(|(ip, primary)| (lan_ip_rank(*ip, *primary), ip.octets()));
    dedup.into_iter().map(|(ip, _)| ip.to_string()).collect()
}

/// Detect local non-loopback IPv4 addresses on this machine, ranked with real LAN IPs first.
pub fn detect_lan_ips() -> Vec<String> {
    let mut raw: Vec<(Ipv4Addr, bool)> = Vec::new();

    // 1. Probe primary outbound interface via UDP connect (sends no actual packets).
    for probe in ["1.1.1.1:80", "192.168.1.1:80", "10.0.0.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(probe).is_ok() {
                if let Ok(local) = sock.local_addr() {
                    if let IpAddr::V4(v4) = local.ip() {
                        if !is_unusable_lan_v4(v4) {
                            raw.push((v4, true));
                            break;
                        }
                    }
                }
            }
        }
    }

    // 2. Enumerate all local IPv4 addresses bound to this host name.
    if let Ok(host) = std::env::var("COMPUTERNAME") {
        let host = host.trim();
        if !host.is_empty() {
            if let Ok(addrs) = format!("{host}:0").to_socket_addrs() {
                for sa in addrs {
                    if let IpAddr::V4(v4) = sa.ip() {
                        raw.push((v4, false));
                    }
                }
            }
        }
    }

    filter_and_sort_lan_ips(raw)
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

    #[test]
    fn lan_ip_filter_skips_tun_and_prioritizes_real_lan() {
        let sorted = filter_and_sort_lan_ips(vec![
            (Ipv4Addr::new(198, 18, 0, 1), true),
            (Ipv4Addr::new(172, 29, 112, 1), false),
            (Ipv4Addr::new(192, 168, 31, 25), false),
            (Ipv4Addr::new(172, 23, 176, 1), false),
            (Ipv4Addr::new(127, 0, 0, 1), false),
        ]);
        assert_eq!(
            sorted,
            vec!["192.168.31.25", "172.23.176.1", "172.29.112.1"]
        );
    }
}
