use crate::dtprep::DtPrepMode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ProxyMode {
    #[default]
    System,
    Direct,
    Custom,
}

impl std::str::FromStr for ProxyMode {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "direct" => Ok(Self::Direct),
            "system" => Ok(Self::System),
            "custom" => Ok(Self::Custom),
            _ => Err(anyhow::anyhow!(crate::strings::CLI_INVALID_PROXY_MODE)),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ProxyOverride {
    #[default]
    Inherit,
    Direct,
    Proxy,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum GuiMode {
    #[default]
    Archive,
    Dedup,
    DtPrep,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProxySettings {
    pub mode: ProxyMode,
    pub custom_url: String,
    pub domestic: ProxyOverride,
    pub nominatim: ProxyOverride,
    pub auto_failover: bool,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            mode: ProxyMode::System,
            custom_url: String::new(),
            domestic: ProxyOverride::Inherit,
            nominatim: ProxyOverride::Inherit,
            auto_failover: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ArchiveSettings {
    pub copy: bool,
    pub infer_city: bool,
    pub infer_hours: f64,
    pub use_mtime: bool,
    pub offline: bool,
    pub sidecars: bool,
    pub dt_prep: bool,
    pub dt_mode: DtPrepMode,
    pub converter: PathBuf,
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        Self {
            copy: true,
            infer_city: true,
            infer_hours: 12.0,
            use_mtime: false,
            offline: false,
            sidecars: false,
            dt_prep: false,
            dt_mode: DtPrepMode::Replace,
            converter: crate::dtprep::default_converter_path(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub amap_key: String,
    pub tianditu_key: String,
    pub proxy: ProxySettings,
    pub last_source: PathBuf,
    pub last_target: PathBuf,
    pub last_mode: GuiMode,
    pub archive: ArchiveSettings,
}

pub struct LoadedSettings {
    pub settings: Settings,
    pub config_corrupt: bool,
}

pub fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "lf1707", "Photo Sort City")
}

pub fn config_path() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().join("settings.json"))
}

pub fn cache_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.cache_dir().to_path_buf())
}

pub fn log_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_local_dir().join("logs"))
}

pub fn load_settings() -> LoadedSettings {
    let Some(path) = config_path() else {
        return LoadedSettings {
            settings: resolve_environment_keys(Settings::default()),
            config_corrupt: false,
        };
    };
    let (settings, corrupt) = load_settings_from(&path);
    LoadedSettings {
        settings: resolve_environment_keys(settings),
        config_corrupt: corrupt,
    }
}

pub fn load_settings_from(path: &Path) -> (Settings, bool) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (Settings::default(), false);
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(settings) => (settings, false),
        Err(_) => (Settings::default(), true),
    }
}

// GUI persistence lands in the next review round; the writer itself is complete.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn save_settings(settings: &Settings) -> anyhow::Result<()> {
    let Some(path) = config_path() else {
        anyhow::bail!(crate::strings::CONFIG_DIR_UNAVAILABLE);
    };
    save_settings_to(settings, &path)
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn save_settings_to(settings: &Settings, path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(settings)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&temporary, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn resolve_environment_keys(mut settings: Settings) -> Settings {
    if settings.amap_key.is_empty() {
        if let Ok(value) = std::env::var("AMAP_KEY") {
            settings.amap_key = value;
        }
    }
    if settings.tianditu_key.is_empty() {
        if let Ok(value) = std::env::var("TIANDITU_KEY") {
            settings.tianditu_key = value;
        }
    }
    if let Ok(value) = std::env::var("PHOTO_SORT_CITY_PROXY") {
        if !value.is_empty() {
            settings.proxy.mode = ProxyMode::Custom;
            settings.proxy.custom_url = value;
        }
    }
    settings
}

pub fn shell_config_candidates() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    home.map(|home| vec![home.join(".zshrc"), home.join(".bashrc")])
        .unwrap_or_default()
}

pub fn lookup_shell_keys() -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for path in shell_config_candidates() {
        if !path.is_file() {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(path) {
            merge_shell_keys(&text, &mut keys);
        }
    }
    keys
}

pub fn merge_shell_keys(text: &str, keys: &mut BTreeMap<String, String>) {
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("export ") else {
            continue;
        };
        let Some((name, raw_value)) = rest.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if !matches!(name, "AMAP_KEY" | "TIANDITU_KEY") || keys.contains_key(name) {
            continue;
        }
        let value = raw_value.trim();
        let value = if matches!(value.chars().next(), Some('"') | Some('\'')) {
            let quote = value.chars().next().unwrap();
            match value[1..].find(quote) {
                Some(end) => value[1..1 + end].to_string(),
                None => value.trim_matches(quote).to_string(),
            }
        } else {
            value.split_whitespace().next().unwrap_or("").to_string()
        };
        if !value.is_empty() {
            keys.insert(name.to_string(), value.to_string());
        }
    }
}

pub fn apply_shell_keys(settings: &mut Settings) {
    let shell = lookup_shell_keys();
    if settings.amap_key.is_empty() {
        settings.amap_key = shell.get("AMAP_KEY").cloned().unwrap_or_default();
    }
    if settings.tianditu_key.is_empty() {
        settings.tianditu_key = shell.get("TIANDITU_KEY").cloned().unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn archive_defaults_prefer_copying() {
        assert!(ArchiveSettings::default().copy);
    }

    #[test]
    fn corrupt_config_falls_back_to_defaults_and_reports_corruption() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{not-json").unwrap();
        let (settings, corrupt) = load_settings_from(&path);
        assert!(corrupt);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn shell_key_lookup_accepts_quotes_and_ignores_other_keys() {
        let mut keys = BTreeMap::new();
        merge_shell_keys(
            "export AMAP_KEY='alpha key'\n# export TIANDITU_KEY=ignored\nexport OTHER=x\nexport TIANDITU_KEY=\"beta\"\n",
            &mut keys,
        );
        assert_eq!(keys.get("AMAP_KEY").map(String::as_str), Some("alpha key"));
        assert_eq!(keys.get("TIANDITU_KEY").map(String::as_str), Some("beta"));
    }

    #[test]
    fn shell_key_stops_at_inline_comment() {
        let mut keys = BTreeMap::new();
        merge_shell_keys("export AMAP_KEY=abc # comment\n", &mut keys);
        assert_eq!(keys.get("AMAP_KEY").map(String::as_str), Some("abc"));
    }

    #[cfg(unix)]
    #[test]
    fn saved_settings_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            amap_key: "secret".into(),
            ..Settings::default()
        };
        save_settings_to(&settings, &path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let (loaded, corrupt) = load_settings_from(&path);
        assert!(!corrupt);
        assert_eq!(loaded.amap_key, "secret");
        let mut names = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, vec![std::ffi::OsString::from("settings.json")]);
    }
}
