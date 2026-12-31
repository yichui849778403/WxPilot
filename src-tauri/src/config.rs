use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mcp_port: u16,
    pub relay_port: u16,
    pub restore_cursor: bool,
    pub show_all_windows: bool,
    pub auto_start_mcp: bool,
    pub theme: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mcp_port: 18084,
            relay_port: 8083,
            restore_cursor: true,
            show_all_windows: false,
            auto_start_mcp: false,
            theme: "system".to_string(),
        }
    }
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
        assert_eq!(cfg.mcp_port, 18084);
        assert_eq!(cfg.relay_port, 8083);
        assert!(cfg.restore_cursor);
        assert!(!cfg.show_all_windows);
        assert!(!cfg.auto_start_mcp);
        assert_eq!(cfg.theme, "system");
    }

    #[test]
    fn partial_json_uses_defaults() {
        let cfg: AppConfig = serde_json::from_str(r#"{"mcp_port": 19000}"#).unwrap();
        assert_eq!(cfg.mcp_port, 19000);
        assert_eq!(cfg.relay_port, 8083);
        assert!(cfg.restore_cursor);
    }
}
