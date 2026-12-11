use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NormalizedProjectPath {
    pub display_path: String,
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub java_home: Option<String>,
    pub ant_home: Option<String>,
    pub last_project: Option<String>,
    pub history: Vec<String>,
    pub open_tabs: Vec<String>,
    pub active_tab_index: usize,
    pub default_db_host: String,
    pub default_db_name: String,
    pub default_db_user: String,
    pub default_db_password: String,
    pub default_portal_domain: String,
    pub tomcat_root: Option<String>,
    pub tomcat_runtime_name: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            java_home: None,
            ant_home: None,
            last_project: None,
            history: Vec::new(),
            open_tabs: Vec::new(),
            active_tab_index: 0,
            default_db_host: "10.51.162.54\\YSZY_UT".to_string(),
            default_db_name: "UT_013".to_string(),
            default_db_user: "UT_013".to_string(),
            default_db_password: "UT_013".to_string(),
            default_portal_domain: "http://localhost:8080".to_string(),
            tomcat_root: None,
            tomcat_runtime_name: None,
        }
    }
}

pub fn get_appdata_dir() -> PathBuf {
    #[cfg(test)]
    {
        return std::env::temp_dir().join("web_helper_test_appdata");
    }
    #[cfg(not(test))]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let trimmed = appdata.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("web_helper");
            }
        }
        if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
            let trimmed = local_appdata.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("web_helper");
            }
        }
        if let Ok(userprofile) = std::env::var("USERPROFILE") {
            let trimmed = userprofile.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed)
                    .join("AppData")
                    .join("Roaming")
                    .join("web_helper");
            }
        }
        PathBuf::from(".").join(".web_helper")
    }
}

pub fn get_settings_file_path() -> PathBuf {
    get_appdata_dir().join("history.json")
}

pub fn format_display_windows_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{}", rest)
    } else if let Some(rest) = s.strip_prefix("\\\\?\\") {
        rest.to_string()
    } else {
        s
    }
}

pub fn canonicalize_project_display_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').replace('/', "\\");
    if trimmed.is_empty() {
        return String::new();
    }
    let stripped = if trimmed.len() > 3 {
        trimmed.trim_end_matches('\\')
    } else {
        trimmed.as_str()
    };
    let candidate = Path::new(stripped);
    if let Ok(canon) = fs::canonicalize(candidate) {
        return format_display_windows_path(&canon);
    }
    stripped.to_string()
}

pub fn normalize_project_key(raw: &str) -> String {
    let display = canonicalize_project_display_path(raw);
    if display.is_empty() {
        return String::new();
    }
    let lower = display.to_lowercase();
    if lower.len() > 3 {
        lower.trim_end_matches('\\').to_string()
    } else {
        lower
    }
}

pub fn normalize_project_path(raw: &str) -> NormalizedProjectPath {
    NormalizedProjectPath {
        display_path: canonicalize_project_display_path(raw),
        key: normalize_project_key(raw),
    }
}

pub fn load_settings() -> AppSettings {
    let path = get_settings_file_path();
    if !path.is_file() {
        let def = AppSettings::default();
        let _ = save_settings(&def);
        return def;
    }

    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str::<AppSettings>(&content).unwrap_or_else(|_| {
            let def = AppSettings::default();
            let _ = save_settings(&def);
            def
        }),
        Err(_) => AppSettings::default(),
    }
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let dir = get_appdata_dir();
    if !dir.exists() {
        fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create AppData directory: {}", e))?;
    }
    let json_str = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {}", e))?;
    let target = get_settings_file_path();
    let tmp = dir.join("history.json.tmp");
    if fs::write(&tmp, &json_str).is_ok() {
        if fs::rename(&tmp, &target).is_ok() {
            return Ok(());
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(&target, json_str).map_err(|e| format!("Failed to save settings: {}", e))?;
    Ok(())
}

pub fn add_to_history(project_path: String) -> AppSettings {
    let mut settings = load_settings();
    let trimmed = project_path.trim().to_string();
    if trimmed.is_empty() {
        return settings;
    }
    let clean = canonicalize_project_display_path(&trimmed);
    let target_key = normalize_project_key(&clean);
    settings.last_project = Some(clean.clone());

    settings
        .history
        .retain(|h| normalize_project_key(h) != target_key);
    settings.history.insert(0, clean);
    if settings.history.len() > 25 {
        settings.history.truncate(25);
    }

    let _ = save_settings(&settings);
    settings
}

pub fn remove_from_history(project_path: String) -> AppSettings {
    let mut settings = load_settings();
    let trimmed = project_path.trim();
    if trimmed.is_empty() {
        return settings;
    }
    let target_key = normalize_project_key(trimmed);
    settings
        .history
        .retain(|h| normalize_project_key(h) != target_key);

    if let Some(ref last) = settings.last_project {
        if normalize_project_key(last) == target_key {
            settings.last_project = settings.history.first().cloned();
        }
    }

    let _ = save_settings(&settings);
    settings
}

pub fn save_open_tabs_state(
    open_tabs: Vec<String>,
    active_tab_index: usize,
) -> Result<AppSettings, String> {
    let mut settings = load_settings();
    let mut deduped = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in open_tabs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clean = canonicalize_project_display_path(trimmed);
        let key = normalize_project_key(&clean);
        if seen.insert(key) {
            deduped.push(clean);
        }
    }

    let bounded_idx = if deduped.is_empty() {
        0
    } else {
        active_tab_index.min(deduped.len() - 1)
    };

    if let Some(active_path) = deduped.get(bounded_idx) {
        settings.last_project = Some(active_path.clone());
    }
    settings.open_tabs = deduped;
    settings.active_tab_index = bounded_idx;
    save_settings(&settings)?;
    Ok(settings)
}

fn clean_optional_setting(raw: Option<&str>) -> Option<String> {
    raw.map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_web_defaults(
    db_host: Option<&str>,
    db_name: Option<&str>,
    db_user: Option<&str>,
    db_password: Option<&str>,
    portal_domain: Option<&str>,
    tomcat_root: Option<&str>,
    tomcat_runtime_name: Option<&str>,
) -> Result<AppSettings, String> {
    let mut settings = load_settings();
    if let Some(v) = clean_optional_setting(db_host) {
        settings.default_db_host = v;
    }
    if let Some(v) = clean_optional_setting(db_name) {
        settings.default_db_name = v;
    }
    if let Some(v) = clean_optional_setting(db_user) {
        settings.default_db_user = v;
    }
    if let Some(v) = db_password {
        settings.default_db_password = v.to_string();
    }
    if let Some(v) = clean_optional_setting(portal_domain) {
        settings.default_portal_domain = v.trim_end_matches('/').to_string();
    }
    if let Some(v) = clean_optional_setting(tomcat_root) {
        settings.tomcat_root = Some(v.replace('\\', "/").trim_end_matches('/').to_string());
    }
    if let Some(v) = clean_optional_setting(tomcat_runtime_name) {
        settings.tomcat_runtime_name = Some(v);
    }
    save_settings(&settings)?;
    Ok(settings)
}

pub fn save_java_home_setting(path: &str) -> Result<(), String> {
    let mut settings = load_settings();
    settings.java_home = Some(path.to_string());
    save_settings(&settings)
}
pub fn save_ant_home_setting(path: &str) -> Result<(), String> {
    let mut settings = load_settings();
    settings.ant_home = Some(path.to_string());
    save_settings(&settings)
}
