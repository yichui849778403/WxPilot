use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Security::Cryptography::{
    CertCloseStore, CertEnumCertificatesInStore, CertGetNameStringW, CertOpenSystemStoreW,
    CERT_NAME_FRIENDLY_DISPLAY_TYPE, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_SZ, REG_VALUE_TYPE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayHealthReport {
    pub relay_port: u16,
    pub proxy_reachable: bool,
    pub proxy_latency_ms: Option<u64>,
    pub system_proxy_enabled: bool,
    pub system_proxy_server: String,
    pub system_proxy_points_to_relay: bool,
    pub relay_ca_installed: bool,
    pub matched_ca_names: Vec<String>,
    pub overall_ready: bool,
}

pub fn check_relay_health(relay_port: u16) -> RelayHealthReport {
    let (proxy_reachable, proxy_latency_ms) = probe_tcp_local(relay_port);
    let (system_proxy_enabled, system_proxy_server) = read_windows_system_proxy();
    let expected_host = format!("127.0.0.1:{relay_port}");
    let expected_localhost = format!("localhost:{relay_port}");
    let system_proxy_points_to_relay = system_proxy_enabled
        && (system_proxy_server.contains(&expected_host)
            || system_proxy_server.to_ascii_lowercase().contains(&expected_localhost));

    let matched_ca_names = find_relay_root_certs();
    let relay_ca_installed = !matched_ca_names.is_empty();
    let overall_ready = proxy_reachable && relay_ca_installed;

    RelayHealthReport {
        relay_port,
        proxy_reachable,
        proxy_latency_ms,
        system_proxy_enabled,
        system_proxy_server,
        system_proxy_points_to_relay,
        relay_ca_installed,
        matched_ca_names,
        overall_ready,
    }
}

fn probe_tcp_local(port: u16) -> (bool, Option<u64>) {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let t0 = Instant::now();
    match TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        Ok(_) => (true, Some(t0.elapsed().as_millis() as u64)),
        Err(_) => (false, None),
    }
}

fn read_windows_system_proxy() -> (bool, String) {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey).is_err() {
            return (false, String::new());
        }

        let enabled = query_reg_dword(hkey, w!("ProxyEnable")).unwrap_or(0) != 0;
        let server = query_reg_string(hkey, w!("ProxyServer")).unwrap_or_default();

        let _ = RegCloseKey(hkey);
        (enabled, server)
    }
}

unsafe fn query_reg_dword(hkey: HKEY, name: PCWSTR) -> Option<u32> {
    let mut val: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    if RegQueryValueExW(
        hkey,
        name,
        None,
        Some(&mut kind),
        Some((&mut val as *mut u32).cast()),
        Some(&mut size),
    )
    .is_ok()
        && kind == REG_DWORD
    {
        Some(val)
    } else {
        None
    }
}

unsafe fn query_reg_string(hkey: HKEY, name: PCWSTR) -> Option<String> {
    let mut size: u32 = 0;
    let mut kind = REG_VALUE_TYPE::default();
    if RegQueryValueExW(hkey, name, None, Some(&mut kind), None, Some(&mut size)).is_err()
        || kind != REG_SZ
        || size < 2
    {
        return None;
    }
    let mut buf = vec![0u16; (size as usize) / 2];
    if RegQueryValueExW(
        hkey,
        name,
        None,
        Some(&mut kind),
        Some(buf.as_mut_ptr().cast()),
        Some(&mut size),
    )
    .is_err()
    {
        return None;
    }
    while buf.last() == Some(&0) {
        buf.pop();
    }
    Some(String::from_utf16_lossy(&buf))
}

fn find_relay_root_certs() -> Vec<String> {
    let mut matches = Vec::new();
    unsafe {
        let Ok(store) = CertOpenSystemStoreW(None, w!("ROOT")) else {
            return matches;
        };

        let mut prev = std::ptr::null();
        loop {
            let ctx = CertEnumCertificatesInStore(store, Some(prev));
            if ctx.is_null() {
                break;
            }
            let simple = read_cert_name(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE);
            let friendly = read_cert_name(ctx, CERT_NAME_FRIENDLY_DISPLAY_TYPE);

            let combined = format!("{simple} {friendly}").to_ascii_lowercase();
            if combined.contains("relay") {
                let display = if !simple.is_empty() { simple } else { friendly };
                if !matches.contains(&display) {
                    matches.push(display);
                }
            }
            prev = ctx;
        }

        let _ = CertCloseStore(Some(store), 0);
    }
    matches
}

unsafe fn read_cert_name(
    ctx: *const windows::Win32::Security::Cryptography::CERT_CONTEXT,
    name_type: u32,
) -> String {
    let mut buf = vec![0u16; 256];
    let len = CertGetNameStringW(ctx, name_type, 0, None, Some(&mut buf));
    if len <= 1 {
        return String::new();
    }
    let usable = (len as usize).saturating_sub(1).min(buf.len());
    String::from_utf16_lossy(&buf[..usable])
}
