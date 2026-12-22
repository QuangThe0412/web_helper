use crate::modules::db_manager::{
    extract_database_from_jdbc_url, extract_sqlserver_from_jdbc_url, parse_properties_lowercased,
    split_property_key_value, unescape_java_property_value,
};
use crate::modules::encoding::{
    detect_and_decode_text, detect_xml_declared_encoding, encode_text, escape_properties_value,
    TextEncoding,
};
use crate::modules::settings::{
    canonicalize_project_display_path, format_display_windows_path, load_settings,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaEnvInfo {
    pub found: bool,
    pub path_version: Option<String>,
    pub java_exe: Option<String>,
    pub java_home: Option<String>,
    pub java_home_version: Option<String>,
    pub classpath_jre: Option<String>,
    pub raw_version_output: Option<String>,
    pub summary_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebConfigFileStatus {
    pub found: bool,
    pub path: Option<String>,
    pub expected_path: String,
    pub needs_fix: bool,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortalJavaRuntimeCheck {
    pub source_path: String,
    pub class_path: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfigCheck {
    pub key: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebProjectInspection {
    pub is_valid_directory: bool,
    pub project_path: String,
    pub project_name: String,
    pub git_branch: Option<String>,
    pub portal_files: Vec<WebConfigFileStatus>,
    pub portal_java_runtime: Vec<PortalJavaRuntimeCheck>,
    pub runtime_config_checks: Vec<RuntimeConfigCheck>,
    pub expected_properties_dir: String,
    pub expected_log_dir: String,
    pub expected_web_lib_rel: String,
    pub web_lib_jar_count: usize,
    pub missing_lib_jars: Vec<String>,
    pub has_web_app_container: bool,
    pub detected_tomcat_path: Option<String>,
    pub derived_tomcat_runtime: String,
    pub default_db_host: String,
    pub default_db_name: String,
    pub default_db_user: String,
    pub default_db_password: String,
    pub default_portal_context_path: String,
    pub default_portal_domain: String,
    pub current_portal_context_path: Option<String>,
    pub current_portal_domain: Option<String>,
    pub current_property_dir: Option<String>,
    pub current_propertie_location: Option<String>,
    pub current_tomcat_runtime: Option<String>,
    pub database_properties: WebConfigFileStatus,
    pub ssoclient_properties: WebConfigFileStatus,
    pub stcliblog4j_properties: WebConfigFileStatus,
    pub web_xml: WebConfigFileStatus,
    pub propertie_location: WebConfigFileStatus,
    pub classpath_file: WebConfigFileStatus,
    pub stclib_app_log: WebConfigFileStatus,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WebAutoConfigRequest {
    pub project_path: String,
    pub db_host: Option<String>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub db_password: Option<String>,
    pub portal_context_path: Option<String>,
    pub portal_domain: Option<String>,
    pub tomcat_root: Option<String>,
    pub tomcat_runtime_name: Option<String>,
    pub log_dir: Option<String>,
    pub property_dir: Option<String>,
    pub propertie_location_dir: Option<String>,
    pub sync_web_lib_jars: Option<bool>,
    pub target_key: Option<String>,
    pub java_source_host: Option<String>,
    pub auto_compile: Option<bool>,
}

impl Default for WebAutoConfigRequest {
    fn default() -> Self {
        Self {
            project_path: String::new(),
            db_host: None,
            db_name: None,
            db_user: None,
            db_password: None,
            portal_context_path: None,
            portal_domain: None,
            tomcat_root: None,
            tomcat_runtime_name: None,
            log_dir: None,
            property_dir: None,
            propertie_location_dir: None,
            sync_web_lib_jars: None,
            target_key: None,
            java_source_host: None,
            auto_compile: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAutoConfigResult {
    pub success: bool,
    pub updated_files: Vec<String>,
    pub skipped_files: Vec<String>,
    pub changes: Vec<String>,
    pub message: String,
    pub inspection: WebProjectInspection,
}

fn should_skip_walk_dir(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "target" | "build" | ".git" | ".svn" | "node_modules" | "classes" | "bin" | "dist"
    )
}

pub fn detect_web_dir(base_proj: &Path) -> PathBuf {
    let wc = base_proj.join("WebContent");
    if wc.is_dir() {
        return wc;
    }
    let maven_web = base_proj.join("src").join("main").join("webapp");
    if maven_web.is_dir() {
        return maven_web;
    }
    wc
}

pub fn detect_web_rel_prefix(base_proj: &Path) -> &'static str {
    if base_proj.join("src").join("main").join("webapp").is_dir()
        && !base_proj.join("WebContent").is_dir()
    {
        "src/main/webapp"
    } else {
        "WebContent"
    }
}

fn file_contains_ant_filter_token(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let (text, _) = detect_and_decode_text(&bytes);
    text.lines().any(|line| {
        let t = line.trim();
        !t.is_empty() && !t.starts_with('#') && t.contains('@')
    })
}

pub fn find_web_config_file(base_proj: &Path, target_filename: &str) -> Option<PathBuf> {
    let mut walker = walkdir::WalkDir::new(base_proj).max_depth(5).into_iter();
    while let Some(entry_res) = walker.next() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if entry.depth() > 0 && entry.file_type().is_dir() {
            let name = entry.file_name().to_string_lossy();
            if should_skip_walk_dir(&name) {
                walker.skip_current_dir();
                continue;
            }
        }
        if entry.file_type().is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(target_filename)
        {
            return Some(entry.path().to_path_buf());
        }
    }
    None
}

fn find_propertie_location_file(base_proj: &Path) -> Option<PathBuf> {
    let root_candidate = base_proj.join("propertie.location");
    if root_candidate.is_file() {
        return Some(root_candidate);
    }
    let classes_candidate = detect_web_dir(base_proj)
        .join("WEB-INF")
        .join("classes")
        .join("propertie.location");
    if classes_candidate.is_file() {
        return Some(classes_candidate);
    }

    let mut walker = walkdir::WalkDir::new(base_proj).max_depth(4).into_iter();
    while let Some(entry_res) = walker.next() {
        let Ok(entry) = entry_res else {
            continue;
        };
        if entry.depth() > 0 && entry.file_type().is_dir() {
            let name = entry.file_name().to_string_lossy();
            if should_skip_walk_dir(&name) {
                walker.skip_current_dir();
                continue;
            }
        }
        if entry.file_type().is_file()
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("propertie.location")
        {
            let p = entry.path().to_path_buf();
            if !file_contains_ant_filter_token(&p) {
                return Some(p);
            }
        }
    }
    None
}

pub(crate) fn find_properties_dir_file(base_proj: &Path, filename: &str) -> Option<PathBuf> {
    let web_dir = detect_web_dir(base_proj);
    for cand in [
        web_dir.join("WEB-INF").join("properties").join(filename),
        base_proj
            .join("WebContent")
            .join("WEB-INF")
            .join("properties")
            .join(filename),
        base_proj
            .join("src")
            .join("main")
            .join("webapp")
            .join("WEB-INF")
            .join("properties")
            .join(filename),
        web_dir.join("WEB-INF").join("classes").join(filename),
        base_proj
            .join("src")
            .join("main")
            .join("resources")
            .join(filename),
        base_proj.join("properties").join(filename),
        base_proj.join(filename),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    find_web_config_file(base_proj, filename)
}

pub(crate) fn find_sso_client_properties_file(base_proj: &Path) -> Option<PathBuf> {
    find_properties_dir_file(base_proj, "ssoclient.properties")
        .or_else(|| find_properties_dir_file(base_proj, "ssoclien.properties"))
}

fn resolve_git_head_file(git_entry: &Path) -> Option<PathBuf> {
    if git_entry.is_dir() {
        let head = git_entry.join("HEAD");
        if head.is_file() {
            return Some(head);
        }
        return None;
    }
    if git_entry.is_file() {
        let content = fs::read_to_string(git_entry).ok()?;
        let line = content.lines().next()?.trim();
        if let Some(rel) = line.strip_prefix("gitdir:") {
            let gd = rel.trim();
            let gd_path = Path::new(gd);
            let resolved = if gd_path.is_absolute() {
                gd_path.to_path_buf()
            } else {
                git_entry.parent()?.join(gd_path)
            };
            let head = resolved.join("HEAD");
            if head.is_file() {
                return Some(head);
            }
        }
    }
    None
}

/// Detect current Git branch name (read-only) by walking up `.git/HEAD` or falling back to `git`.
pub fn detect_git_branch(base_proj: &Path) -> Option<String> {
    if !base_proj.is_dir() {
        return None;
    }
    let mut cur = Some(base_proj);
    for _ in 0..8 {
        let Some(dir) = cur else {
            break;
        };
        let git_entry = dir.join(".git");
        if let Some(head_pb) = resolve_git_head_file(&git_entry) {
            if let Ok(raw) = fs::read_to_string(&head_pb) {
                let trimmed = raw.trim();
                if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
                    let b = branch.trim();
                    if !b.is_empty() {
                        return Some(b.to_string());
                    }
                } else if let Some(rest) = trimmed.strip_prefix("ref:") {
                    let r = rest.trim().rsplit('/').next().unwrap_or("").trim();
                    if !r.is_empty() {
                        return Some(r.to_string());
                    }
                } else if !trimmed.is_empty() {
                    let short: String = trimmed.chars().take(7).collect();
                    return Some(format!("detached@{}", short));
                }
            }
        }
        cur = dir.parent();
    }

    let mut cmd = Command::new("git");
    cmd.args([
        "-C",
        &base_proj.to_string_lossy(),
        "rev-parse",
        "--abbrev-ref",
        "HEAD",
    ]);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !branch.is_empty() {
                return Some(branch);
            }
        }
    }
    None
}

fn find_web_xml_file(base_proj: &Path) -> Option<PathBuf> {
    let web_dir = detect_web_dir(base_proj);
    for cand in [
        web_dir.join("WEB-INF").join("web.xml"),
        base_proj.join("WebContent").join("WEB-INF").join("web.xml"),
        base_proj
            .join("src")
            .join("main")
            .join("webapp")
            .join("WEB-INF")
            .join("web.xml"),
        base_proj.join("WEB-INF").join("web.xml"),
    ] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    find_web_config_file(base_proj, "web.xml")
}

fn scan_dir_for_tomcat(parent_dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(parent_dir) else {
        return;
    };
    let mut matches: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            if !p.is_dir() {
                return false;
            }
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            (name.starts_with("apache-tomcat") || name.starts_with("tomcat"))
                && (p.join("bin").is_dir() || p.join("lib").is_dir() || p.join("conf").is_dir())
        })
        .collect();
    matches.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    out.extend(matches);
}

/// Detect local Apache Tomcat root path from saved settings, project ancestors, env vars, or standard drives.
pub fn detect_local_tomcat(project_path: &str) -> Option<String> {
    let settings = load_settings();
    if let Some(ref saved) = settings.tomcat_root {
        let p = PathBuf::from(saved.trim().replace('/', "\\"));
        if !saved.trim().is_empty() {
            // A selected installation is authoritative; report invalid paths instead of switching instances.
            return Some(format_display_windows_path(&p).replace('\\', "/"));
        }
    }

    let mut candidates = Vec::new();
    let clean_proj = project_path.trim().trim_matches('"').replace('/', "\\");
    let mut cur = Path::new(&clean_proj).parent();
    for _ in 0..3 {
        if let Some(anc) = cur {
            scan_dir_for_tomcat(anc, &mut candidates);
            cur = anc.parent();
        } else {
            break;
        }
    }

    for env_key in ["CATALINA_HOME", "TOMCAT_HOME", "TOMCAT_ROOT"] {
        if let Ok(val) = std::env::var(env_key) {
            let p = PathBuf::from(val.trim().trim_matches('"'));
            if p.is_dir() {
                candidates.push(p);
            }
        }
    }

    for base in [
        "C:\\",
        "D:\\",
        "C:\\Program Files\\Apache Software Foundation",
        "C:\\Program Files (x86)\\Apache Software Foundation",
    ] {
        scan_dir_for_tomcat(Path::new(base), &mut candidates);
    }

    candidates
        .into_iter()
        .find(|p| p.is_dir())
        .map(|p| format_display_windows_path(&p).replace('\\', "/"))
}

/// Derive Eclipse WTP Tomcat runtime target name (e.g. `Apache Tomcat v11.0`) from folder path.
pub fn derive_eclipse_tomcat_runtime_name(tomcat_path: Option<&str>) -> String {
    if let Some(raw) = tomcat_path.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_lowercase();
        let leaf = Path::new(&lower)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(lower);
        if let Some(pos) = leaf.find("tomcat") {
            let after = &leaf[pos + "tomcat".len()..];
            let digits: String = after
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let mut parts = digits.split('.').filter(|p| !p.is_empty());
            if let Some(maj) = parts.next() {
                let min = parts.next().unwrap_or("0");
                return format!("Apache Tomcat v{}.{}", maj, min);
            }
        }
    }
    "Apache Tomcat v11.0".to_string()
}

pub fn list_web_lib_jars(base_proj: &Path) -> Vec<String> {
    let lib_dir = detect_web_dir(base_proj).join("WEB-INF").join("lib");
    let Ok(rd) = fs::read_dir(lib_dir) else {
        return Vec::new();
    };
    let mut jars: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.to_lowercase().ends_with(".jar") {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    jars.sort_by_key(|a| a.to_lowercase());
    jars
}

fn normalize_slash_trim(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

fn escape_properties_backslashes_preserve_slashes(val: &str) -> String {
    let trimmed = val.trim();
    let mut out = String::with_capacity(trimmed.len() + 2);
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' {
            if i + 1 < chars.len() && chars[i + 1] == '\\' {
                out.push_str("\\\\");
                i += 2;
                continue;
            }
            out.push_str("\\\\");
        } else {
            out.push(chars[i]);
        }
        i += 1;
    }
    escape_properties_value(&out)
}

fn escape_properties_host_backslashes(val: &str) -> String {
    let normalized = val.trim().replace('/', "\\");
    escape_properties_backslashes_preserve_slashes(&normalized)
}

fn rewrite_jdbc_url(
    raw_url: &str,
    target_server: &str,
    target_db: &str,
    escape_backslashes: bool,
) -> String {
    let clean_server = target_server.trim().replace('/', "\\");
    let lower = raw_url.to_lowercase();
    let mut updated = raw_url.to_string();

    if let Some(scheme_idx) = lower.find("jdbc:sqlserver://") {
        let prefix = &raw_url[..scheme_idx + "jdbc:sqlserver://".len()];
        let after = &raw_url[scheme_idx + "jdbc:sqlserver://".len()..];
        let mut parts: Vec<String> = after.split(';').map(|s| s.to_string()).collect();
        if !parts.is_empty() {
            parts[0] = clean_server.clone();
        }
        let mut replaced_db = false;
        for part in parts.iter_mut().skip(1) {
            let p_trim = part.trim();
            let p_low = p_trim.to_lowercase();
            if p_low.starts_with("databasename=") {
                *part = format!("databaseName={}", target_db.trim());
                replaced_db = true;
            } else if p_low.starts_with("database=") {
                *part = format!("database={}", target_db.trim());
                replaced_db = true;
            }
        }
        if !replaced_db {
            parts.push(format!("databaseName={}", target_db.trim()));
        }
        updated = format!("{}{}", prefix, parts.join(";"));
    } else if lower.starts_with("jdbc:postgresql://") || lower.starts_with("jdbc:mysql://") {
        if let Some(scheme_end) = raw_url.find("://") {
            let scheme = &raw_url[..scheme_end + 3];
            let rest = &raw_url[scheme_end + 3..];
            let query = rest.find('?').map(|i| &rest[i..]).unwrap_or("");
            updated = format!(
                "{}{}/{}{}",
                scheme,
                clean_server.replace('\\', ":"),
                target_db.trim(),
                query
            );
        }
    }

    if escape_backslashes {
        escape_properties_backslashes_preserve_slashes(&updated)
    } else {
        updated
    }
}

fn split_server_host_and_instance(server: &str) -> (&str, Option<&str>) {
    let trimmed = server.trim();
    if let Some(idx) = trimmed.find('\\') {
        (&trimmed[..idx], Some(trimmed[idx + 1..].trim()))
    } else if let Some(idx) = trimmed.find(':') {
        (&trimmed[..idx], Some(trimmed[idx + 1..].trim()))
    } else {
        (trimmed, None)
    }
}

fn is_db_host_key(lower: &str) -> bool {
    matches!(
        lower,
        "host" | "db.host" | "database.host" | "server" | "db.server" | "pom.db.host.value"
    )
}

fn is_db_port_or_instance_key(lower: &str) -> bool {
    matches!(
        lower,
        "port"
            | "db.port"
            | "database.port"
            | "instance"
            | "db.instance"
            | "pom.db.port.value"
            | "pom.db.instance.value"
    )
}

fn is_db_name_key(lower: &str) -> bool {
    matches!(
        lower,
        "database"
            | "databasename"
            | "db.database"
            | "db.name"
            | "database.name"
            | "servicename"
            | "pom.db.database.value"
            | "pom.db.name.value"
            | "pom.db.servicename.value"
    )
}

fn is_db_user_key(lower: &str) -> bool {
    matches!(
        lower,
        "user" | "username" | "db.user" | "db.username" | "database.user" | "pom.db.user.value"
    )
}

fn is_db_password_key(lower: &str) -> bool {
    matches!(
        lower,
        "pswd"
            | "password"
            | "db.pswd"
            | "db.password"
            | "database.password"
            | "pom.db.pswd.value"
            | "pom.db.password.value"
    )
}

fn is_db_url_key(lower: &str) -> bool {
    matches!(lower, "url" | "jdbc.url" | "db.url" | "database.url")
}

fn check_database_properties_needs_fix(
    prop_file: &Path,
    expected_host: &str,
    expected_db: &str,
    expected_user: &str,
    expected_password: &str,
) -> (bool, String) {
    let map = parse_properties_lowercased(prop_file);
    let mut mismatches = Vec::new();

    if let Some(url) = map
        .get("url")
        .or_else(|| map.get("jdbc.url"))
        .or_else(|| map.get("db.url"))
    {
        if let Some(srv) = extract_sqlserver_from_jdbc_url(url) {
            if !srv.eq_ignore_ascii_case(expected_host.trim()) {
                mismatches.push(format!("host={}", srv));
            }
        }
        if let Some(db) = extract_database_from_jdbc_url(url) {
            if !db.eq_ignore_ascii_case(expected_db.trim()) {
                mismatches.push(format!("db={}", db));
            }
        }
    }

    if let Some(h) = map
        .get("host")
        .or_else(|| map.get("db.host"))
        .or_else(|| map.get("database.host"))
    {
        let (exp_host_only, exp_inst) = split_server_host_and_instance(expected_host);
        let matches_full = h.eq_ignore_ascii_case(expected_host.trim());
        let matches_split = exp_inst.is_some() && h.eq_ignore_ascii_case(exp_host_only);
        if !matches_full && !matches_split {
            mismatches.push(format!("host={}", h));
        }
    }
    if let Some(db) = map
        .get("database")
        .or_else(|| map.get("databasename"))
        .or_else(|| map.get("db.name"))
    {
        if !db.eq_ignore_ascii_case(expected_db.trim()) {
            mismatches.push(format!("db={}", db));
        }
    }
    if let Some(u) = map
        .get("user")
        .or_else(|| map.get("db.user"))
        .or_else(|| map.get("username"))
    {
        if u != expected_user.trim() {
            mismatches.push(format!("user={}", u));
        }
    }
    if let Some(p) = map
        .get("pswd")
        .or_else(|| map.get("password"))
        .or_else(|| map.get("db.password"))
    {
        if p != expected_password {
            mismatches.push("password differs".to_string());
        }
    }

    if mismatches.is_empty() {
        (false, format!("{} @ {}", expected_db, expected_host))
    } else {
        (true, format!("Needs update: {}", mismatches.join(", ")))
    }
}

fn check_ssoclient_needs_fix(
    sso_file: &Path,
    _expected_ctx: &str,
    expected_domain: &str,
) -> (bool, Option<String>, Option<String>, String) {
    let map = parse_properties_lowercased(sso_file);
    let cur_ctx = map.get("portalcontextpath").cloned();
    let cur_dom = map.get("portaldomain").cloned();

    let dom_ok = cur_dom
        .as_deref()
        .map(|v| {
            normalize_slash_trim(v).eq_ignore_ascii_case(&normalize_slash_trim(expected_domain))
        })
        .unwrap_or(false);

    let needs_fix = !dom_ok;
    let detail = if needs_fix {
        format!(
            "ctx={}, domain={}",
            cur_ctx.as_deref().unwrap_or("(missing)"),
            cur_dom.as_deref().unwrap_or("(missing)")
        )
    } else {
        format!("PortalDomain OK: {}", expected_domain)
    };
    (needs_fix, cur_ctx, cur_dom, detail)
}

fn check_log4j_needs_fix(log4j_file: &Path, project_slash: &str) -> (bool, String) {
    let Ok(bytes) = fs::read(log4j_file) else {
        return (false, "Unreadable".to_string());
    };
    let (text, _) = detect_and_decode_text(&bytes);
    let expected_prefix = format!("{}/log/", project_slash.trim_end_matches('/'));
    let expected_lower = expected_prefix.to_lowercase();
    let mut appender_count = 0usize;
    let mut bad_count = 0usize;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        if let Some(idx) = trimmed.find('=') {
            let key = trimmed[..idx].trim().to_lowercase();
            let val = unescape_java_property_value(trimmed[idx + 1..].trim());
            if key.starts_with("log4j.appender.") && key.ends_with(".file") {
                appender_count += 1;
                let norm = val.replace('\\', "/").to_lowercase();
                if !norm.starts_with(&expected_lower) {
                    bad_count += 1;
                }
            }
        }
    }

    if appender_count == 0 {
        (false, "No File appenders found".to_string())
    } else if bad_count > 0 {
        (
            true,
            format!(
                "{}/{} log appenders point outside local log/",
                bad_count, appender_count
            ),
        )
    } else {
        (
            false,
            format!("All {} log appenders -> local log/", appender_count),
        )
    }
}

fn xml_comment_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("<!--") {
        let start = cursor + rel;
        let search_end = start + 4;
        if let Some(end_rel) = text[search_end..].find("-->") {
            let end = search_end + end_rel + 3;
            ranges.push((start, end));
            cursor = end;
        } else {
            ranges.push((start, text.len()));
            break;
        }
    }
    ranges
}

fn is_inside_ranges(pos: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(start, end)| pos >= start && pos < end)
}

fn mask_xml_comments(text: &str) -> String {
    let ranges = xml_comment_ranges(text);
    if ranges.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (start, end) in ranges {
        out.push_str(&text[cursor..start]);
        for ch in text[start..end].chars() {
            if ch == '\n' || ch == '\r' {
                out.push(ch);
            } else {
                out.push(' ');
            }
        }
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

fn find_ascii_icase(haystack: &str, needle_lower: &str, from: usize) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || from >= h.len() || n.len() > h.len() - from {
        return None;
    }
    let limit = h.len() - n.len();
    for i in from..=limit {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return Some(i);
        }
    }
    None
}

fn find_uncommented_ascii_icase(
    haystack: &str,
    needle_lower: &str,
    from: usize,
    comments: &[(usize, usize)],
) -> Option<usize> {
    let mut cursor = from;
    while let Some(pos) = find_ascii_icase(haystack, needle_lower, cursor) {
        if !is_inside_ranges(pos, comments) {
            return Some(pos);
        }
        cursor = pos + needle_lower.len();
    }
    None
}

fn extract_web_xml_property_dir_from_text(text: &str) -> Option<String> {
    let comments = xml_comment_ranges(text);
    let mut search_from = 0usize;
    while let Some(pos) =
        find_uncommented_ascii_icase(text, "property-dir", search_from, &comments)
    {
        let before = &text[..pos];
        let after = &text[pos + "property-dir".len()..];
        let is_param_name = before.trim_end().ends_with('>')
            && after.trim_start().len() >= "</param-name>".len()
            && after.trim_start()[.."</param-name>".len()].eq_ignore_ascii_case("</param-name>");
        if is_param_name {
            if let Some(val_tag) = find_uncommented_ascii_icase(
                text,
                "<param-value>",
                pos + "property-dir".len(),
                &comments,
            ) {
                let val_start = val_tag + "<param-value>".len();
                if let Some(val_end) =
                    find_uncommented_ascii_icase(text, "</param-value>", val_start, &comments)
                {
                    return Some(text[val_start..val_end].trim().to_string());
                }
            }
        }
        search_from = pos + "property-dir".len();
    }
    None
}

fn extract_web_xml_tag_value(text: &str, tag: &str) -> Option<String> {
    let comments = xml_comment_ranges(text);
    let open_lower = format!("<{}>", tag.to_lowercase());
    let close_lower = format!("</{}>", tag.to_lowercase());
    let open_pos = find_uncommented_ascii_icase(text, &open_lower, 0, &comments)?;
    let val_start = open_pos + open_lower.len();
    let val_end = find_uncommented_ascii_icase(text, &close_lower, val_start, &comments)?;
    Some(text[val_start..val_end].trim().to_string())
}

pub fn extract_web_xml_property_dir(web_xml_file: &Path) -> Option<String> {
    let bytes = fs::read(web_xml_file).ok()?;
    let (text, _) = detect_and_decode_text(&bytes);
    extract_web_xml_property_dir_from_text(&text)
}

fn check_propertie_location_needs_fix(
    prop_loc_file: &Path,
    expected_props_dir_slash: &str,
) -> (bool, Option<String>, String) {
    let Ok(bytes) = fs::read(prop_loc_file) else {
        return (false, None, "Unreadable".to_string());
    };
    let (text, _) = detect_and_decode_text(&bytes);
    let current = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .map(|s| s.to_string());
    let expected_norm = normalize_slash_trim(expected_props_dir_slash).to_lowercase();

    match current {
        Some(ref cur) => {
            let cur_norm = normalize_slash_trim(cur).to_lowercase();
            let needs_fix = cur_norm != expected_norm;
            let detail = if needs_fix {
                format!("Current: {}", cur)
            } else {
                format!("Matches local {}", expected_props_dir_slash)
            };
            (needs_fix, current, detail)
        }
        None => (true, None, "Empty propertie.location".to_string()),
    }
}

fn parse_classpath_tomcat_and_libs(
    classpath_file: &Path,
) -> (Option<String>, HashSet<String>, bool, bool) {
    let Ok(bytes) = fs::read(classpath_file) else {
        return (None, HashSet::new(), false, false);
    };
    let (text, _) = detect_and_decode_text(&bytes);
    let masked = mask_xml_comments(&text);
    let mut tomcat_runtime: Option<String> = None;
    let mut lib_paths = HashSet::new();
    let mut has_external_tomcat_jar = false;
    let mut has_web_app_container = false;
    const TOMCAT_PREFIX: &str =
        "org.eclipse.jst.server.core.container/org.eclipse.jst.server.tomcat.runtimeTarget/";
    const WEB_APP_CONTAINER: &str = "org.eclipse.jst.j2ee.internal.web.container";

    for line in masked.lines() {
        let trimmed = line.trim();
        if let Some(path_idx) = trimmed.find("path=\"") {
            let rest = &trimmed[path_idx + "path=\"".len()..];
            if let Some(end_q) = rest.find('"') {
                let pval = rest[..end_q].trim();
                let norm = pval.replace('\\', "/").to_lowercase();
                if norm.contains(WEB_APP_CONTAINER) {
                    has_web_app_container = true;
                }
                if let Some(t_idx) = pval.find(TOMCAT_PREFIX) {
                    tomcat_runtime = Some(pval[t_idx + TOMCAT_PREFIX.len()..].to_string());
                }
                if trimmed.contains("kind=\"lib\"") {
                    lib_paths.insert(norm.clone());
                    if let Some(fname) = Path::new(&norm).file_name().and_then(|n| n.to_str()) {
                        lib_paths.insert(fname.to_string());
                    }
                    if norm.contains("tomcat") && Path::new(pval).is_absolute() {
                        has_external_tomcat_jar = true;
                    }
                }
            }
        }
    }

    (
        tomcat_runtime,
        lib_paths,
        has_external_tomcat_jar,
        has_web_app_container,
    )
}

fn parse_classpath_jre_container(classpath_file: &Path) -> Option<String> {
    let bytes = fs::read(classpath_file).ok()?;
    let (text, _) = detect_and_decode_text(&bytes);
    const JRE_PREFIX: &str = "org.eclipse.jdt.launching.JRE_CONTAINER";
    for line in text.lines() {
        if let Some(idx) = line.find("path=\"") {
            let rest = &line[idx + "path=\"".len()..];
            if let Some(end_q) = rest.find('"') {
                let pval = rest[..end_q].trim();
                if pval.starts_with(JRE_PREFIX) {
                    let trimmed = pval
                        .strip_prefix(JRE_PREFIX)
                        .unwrap_or("")
                        .trim_start_matches('/');
                    return Some(if trimmed.is_empty() {
                        JRE_PREFIX.to_string()
                    } else {
                        trimmed.to_string()
                    });
                }
            }
        }
    }
    None
}

fn extract_java_version_from_output(raw: &str) -> Option<String> {
    for line in raw.lines() {
        if let Some(q1) = line.find('"') {
            let rest = &line[q1 + 1..];
            if let Some(q2) = rest.find('"') {
                let ver = rest[..q2].trim();
                if !ver.is_empty() {
                    return Some(ver.to_string());
                }
            }
        }
    }
    None
}

fn run_java_version(java_cmd: &Path) -> (Option<String>, Option<String>) {
    let mut cmd = Command::new(java_cmd);
    cmd.arg("-version");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let Ok(output) = cmd.output() else {
        return (None, None);
    };
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let combined = match (stderr.is_empty(), stdout.is_empty()) {
        (false, false) => format!("{}\n{}", stderr, stdout),
        (false, true) => stderr,
        (true, false) => stdout,
        (true, true) => String::new(),
    };
    if combined.is_empty() {
        return (None, None);
    }
    let ver = extract_java_version_from_output(&combined);
    (ver, Some(combined))
}

fn scan_common_windows_jdks() -> Option<(String, String, Option<String>)> {
    #[cfg(windows)]
    {
        let mut bases: Vec<PathBuf> = Vec::new();
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(env_key) {
                let bp = Path::new(&base);
                for vendor in [
                    "Java",
                    "Eclipse Adoptium",
                    "AdoptOpenJDK",
                    "Amazon Corretto",
                    "Microsoft",
                    "Zulu",
                    "BellSoft",
                ] {
                    bases.push(bp.join(vendor));
                }
            }
        }
        bases.push(PathBuf::from("C:\\"));
        bases.push(PathBuf::from("D:\\"));

        let mut candidates: Vec<PathBuf> = Vec::new();
        for base_dir in bases {
            if let Ok(rd) = fs::read_dir(&base_dir) {
                for entry in rd.filter_map(|e| e.ok()) {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                    if name.starts_with("jdk") || name.starts_with("jre") {
                        let exe = p.join("bin").join("java.exe");
                        if exe.is_file() {
                            candidates.push(exe);
                        }
                    }
                }
            }
        }
        candidates.sort_by(|a, b| b.cmp(a));
        for exe in candidates {
            let (ver_opt, raw_opt) = run_java_version(&exe);
            if let Some(ver) = ver_opt {
                return Some((ver, exe.to_string_lossy().to_string(), raw_opt));
            }
        }
    }
    None
}

/// Detect local Java / JDK environment from PATH, `JAVA_HOME`, common JDK folders, and `.classpath` JRE container.
pub fn detect_java_env(project_path: Option<&str>) -> JavaEnvInfo {
    let (path_version, mut raw_version_output) = run_java_version(Path::new("java"));

    let mut java_exe = {
        #[cfg(windows)]
        {
            let mut cmd = Command::new("where");
            cmd.arg("java");
            cmd.creation_flags(0x08000000);
            cmd.output().ok().and_then(|out| {
                if !out.status.success() {
                    return None;
                }
                String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(|s| s.to_string())
            })
        }
        #[cfg(not(windows))]
        {
            None
        }
    };

    let java_home = std::env::var("JAVA_HOME")
        .ok()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty());

    let mut java_home_raw: Option<String> = None;
    let java_home_version = java_home.as_deref().and_then(|home| {
        #[cfg(windows)]
        let bin = Path::new(home).join("bin").join("java.exe");
        #[cfg(not(windows))]
        let bin = Path::new(home).join("bin").join("java");
        if bin.is_file() {
            let (ver, raw) = run_java_version(&bin);
            java_home_raw = raw;
            if java_exe.is_none() {
                java_exe = Some(bin.to_string_lossy().to_string());
            }
            ver
        } else {
            None
        }
    });

    if raw_version_output.is_none() {
        raw_version_output = java_home_raw;
    }

    let mut scanned_version: Option<String> = None;
    if path_version.is_none() && java_home_version.is_none() {
        if let Some((ver, exe, raw)) = scan_common_windows_jdks() {
            scanned_version = Some(ver);
            if java_exe.is_none() {
                java_exe = Some(exe);
            }
            if raw_version_output.is_none() {
                raw_version_output = raw;
            }
        }
    }

    let classpath_jre = project_path
        .map(|p| p.trim().trim_matches('"').replace('/', "\\"))
        .filter(|p| !p.is_empty())
        .and_then(|p| {
            let cp = Path::new(&p).join(".classpath");
            if cp.is_file() {
                parse_classpath_jre_container(&cp)
            } else {
                None
            }
        });

    let found = path_version.is_some() || java_home_version.is_some() || scanned_version.is_some();
    let summary_label = match (&path_version, &java_home_version, &scanned_version) {
        (Some(pv), Some(hv), _) if pv != hv => format!("JDK {} (HOME: {})", pv, hv),
        (Some(pv), _, _) => format!("JDK {}", pv),
        (None, Some(hv), _) => format!("JDK {}", hv),
        (None, None, Some(sv)) => format!("JDK {}", sv),
        (None, None, None) => "Not found".to_string(),
    };

    JavaEnvInfo {
        found,
        path_version: path_version.or(scanned_version),
        java_exe,
        java_home,
        java_home_version,
        classpath_jre,
        raw_version_output,
        summary_label,
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn find_stclib_app_log_file(
    base_proj: &Path,
    log4j_file: Option<&Path>,
) -> (Option<PathBuf>, PathBuf) {
    let mut configured_path: Option<PathBuf> = None;

    if let Some(lf) = log4j_file {
        if let Ok(bytes) = fs::read(lf) {
            let (text, _) = detect_and_decode_text(&bytes);
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                    continue;
                }
                if let Some(idx) = trimmed.find('=') {
                    let key = trimmed[..idx].trim().to_lowercase();
                    if key.starts_with("log4j.appender.") && key.ends_with(".file") {
                        let val = unescape_java_property_value(trimmed[idx + 1..].trim());
                        let val_lower = val.to_lowercase();
                        if key.contains("stclibapp") || val_lower.contains("stclibapp") {
                            let clean = val.trim().trim_matches('"').replace('/', "\\");
                            if !clean.is_empty() {
                                let raw_pb = PathBuf::from(&clean);
                                let pb = if raw_pb.is_relative() {
                                    base_proj.join(raw_pb)
                                } else {
                                    raw_pb
                                };
                                if pb.is_file() {
                                    return (Some(pb.clone()), pb);
                                }
                                if configured_path.is_none() {
                                    configured_path = Some(pb);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let local_log = base_proj.join("log").join("stclibApp.log");
    if local_log.is_file() {
        return (Some(local_log.clone()), local_log);
    }
    let local_logs = base_proj.join("logs").join("stclibApp.log");
    if local_logs.is_file() {
        return (Some(local_logs.clone()), local_logs);
    }

    (None, configured_path.unwrap_or(local_log))
}

/// Inspect a Web Dev project and check the project configuration files.
pub fn inspect_web_project(project_path: &str) -> WebProjectInspection {
    let settings = load_settings();
    let clean_raw = project_path.trim().trim_matches('"').replace('/', "\\");
    let display_proj = canonicalize_project_display_path(&clean_raw);
    let base_proj = Path::new(&display_proj);
    let is_valid_directory = !display_proj.is_empty() && base_proj.is_dir();

    let project_name = base_proj
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "web-project".to_string());

    let web_rel_prefix = detect_web_rel_prefix(base_proj);
    let web_dir = detect_web_dir(base_proj);
    let web_lib_rel = format!("{}/WEB-INF/lib", web_rel_prefix);

    let proj_slash = display_proj
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string();
    let expected_props_dir_pb = web_dir.join("WEB-INF").join("properties");
    let expected_properties_dir =
        format_display_windows_path(&expected_props_dir_pb).replace('\\', "/");
    let expected_log_dir = format!("{}/log", proj_slash);

    let detected_tomcat_path = detect_local_tomcat(&display_proj);
    let derived_tomcat_runtime = parse_classpath_tomcat_and_libs(&base_proj.join(".classpath"))
        .0
        .or_else(|| settings.tomcat_runtime_name.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| derive_eclipse_tomcat_runtime_name(detected_tomcat_path.as_deref()));

    let default_db_host = settings.default_db_host.clone();
    let default_db_name = settings.default_db_name.clone();
    let default_db_user = settings.default_db_user.clone();
    let default_db_password = settings.default_db_password.clone();
    let default_portal_context_path = format!("/{}", project_name);
    let default_portal_domain = detected_tomcat_path
        .as_deref()
        .and_then(|path| {
            crate::modules::tomcat_manager::inspect_tomcat_config(Some(path), None).configured_url
        })
        .unwrap_or_else(|| settings.default_portal_domain.clone());

    let exp_db_path =
        format_display_windows_path(&expected_props_dir_pb.join("database.properties"));
    let exp_sso_path =
        format_display_windows_path(&expected_props_dir_pb.join("ssoclient.properties"));
    let exp_log4j_path =
        format_display_windows_path(&expected_props_dir_pb.join("stcliblog4j.properties"));
    let exp_webxml_path = format_display_windows_path(&web_dir.join("WEB-INF").join("web.xml"));
    let exp_proploc_path = format_display_windows_path(&base_proj.join("propertie.location"));
    let exp_cp_path = format_display_windows_path(&base_proj.join(".classpath"));
    let exp_applog_path = format_display_windows_path(&base_proj.join("log").join("stclibApp.log"));

    if !is_valid_directory {
        let missing_status = |expected: String| WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: expected,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "Project directory does not exist.".to_string(),
        };
        return WebProjectInspection {
            is_valid_directory: false,
            project_path: display_proj,
            project_name,
            git_branch: None,
            portal_files: Vec::new(),
            portal_java_runtime: Vec::new(),
            runtime_config_checks: Vec::new(),
            expected_properties_dir,
            expected_log_dir,
            expected_web_lib_rel: web_lib_rel,
            web_lib_jar_count: 0,
            missing_lib_jars: Vec::new(),
            has_web_app_container: false,
            detected_tomcat_path,
            derived_tomcat_runtime,
            default_db_host,
            default_db_name,
            default_db_user,
            default_db_password,
            default_portal_context_path,
            default_portal_domain,
            current_portal_context_path: None,
            current_portal_domain: None,
            current_property_dir: None,
            current_propertie_location: None,
            current_tomcat_runtime: None,
            database_properties: missing_status(exp_db_path),
            ssoclient_properties: missing_status(exp_sso_path),
            stcliblog4j_properties: missing_status(exp_log4j_path),
            web_xml: missing_status(exp_webxml_path),
            propertie_location: missing_status(exp_proploc_path),
            classpath_file: missing_status(exp_cp_path),
            stclib_app_log: missing_status(exp_applog_path),
            error_message: Some("Selected project directory does not exist.".to_string()),
        };
    }

    // 1. database.properties
    let db_pb = find_properties_dir_file(base_proj, "database.properties");
    let database_properties = match db_pb {
        Some(ref p) => {
            let (needs_fix, detail) = check_database_properties_needs_fix(
                p,
                &default_db_host,
                &default_db_name,
                &default_db_user,
                &default_db_password,
            );
            WebConfigFileStatus {
                found: true,
                path: Some(format_display_windows_path(p)),
                expected_path: exp_db_path,
                needs_fix,
                status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
                detail,
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_db_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "database.properties not found".to_string(),
        },
    };

    // 2. ssoclient.properties (also supports ssoclien.properties fallback)
    let sso_pb = find_sso_client_properties_file(base_proj);
    let mut current_portal_context_path = None;
    let mut current_portal_domain = None;
    let ssoclient_properties = match sso_pb {
        Some(ref p) => {
            let (needs_fix, cur_ctx, cur_dom, detail) =
                check_ssoclient_needs_fix(p, &default_portal_context_path, &default_portal_domain);
            current_portal_context_path = cur_ctx;
            current_portal_domain = cur_dom;
            WebConfigFileStatus {
                found: true,
                path: Some(format_display_windows_path(p)),
                expected_path: exp_sso_path,
                needs_fix,
                status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
                detail,
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_sso_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "ssoclient.properties not found".to_string(),
        },
    };

    // 3. stcliblog4j.properties
    let log4j_pb = find_properties_dir_file(base_proj, "stcliblog4j.properties");
    let stcliblog4j_properties = match log4j_pb {
        Some(ref p) => {
            let (needs_fix, detail) = check_log4j_needs_fix(p, &proj_slash);
            WebConfigFileStatus {
                found: true,
                path: Some(format_display_windows_path(p)),
                expected_path: exp_log4j_path,
                needs_fix,
                status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
                detail,
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_log4j_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "stcliblog4j.properties not found".to_string(),
        },
    };

    // Actual props dir if properties exist elsewhere in tree
    let actual_props_dir_slash = log4j_pb
        .as_deref()
        .or(db_pb.as_deref())
        .or(sso_pb.as_deref())
        .and_then(|p| p.parent())
        .map(|d| format_display_windows_path(d).replace('\\', "/"))
        .unwrap_or_else(|| expected_properties_dir.clone());

    // 4. web.xml
    let webxml_pb = find_web_xml_file(base_proj);
    let mut current_property_dir = None;
    let web_xml = match webxml_pb {
        Some(ref p) => {
            let content = fs::read(p)
                .map(|bytes| detect_and_decode_text(&bytes).0)
                .unwrap_or_default();
            current_property_dir = extract_web_xml_property_dir_from_text(&content);
            let prop_needs_fix = match current_property_dir {
                Some(ref cur) => {
                    normalize_slash_trim(cur).to_lowercase()
                        != normalize_slash_trim(&actual_props_dir_slash).to_lowercase()
                }
                None => false,
            };
            let req_enc = extract_web_xml_tag_value(&content, "request-character-encoding");
            let res_enc = extract_web_xml_tag_value(&content, "response-character-encoding");
            let req_enc_ok = req_enc
                .as_deref()
                .map(|v| v.eq_ignore_ascii_case("MS932"))
                .unwrap_or(false);
            let res_enc_ok = res_enc
                .as_deref()
                .map(|v| v.eq_ignore_ascii_case("MS932"))
                .unwrap_or(false);
            let needs_fix = prop_needs_fix || !req_enc_ok || !res_enc_ok;
            let mut notes = Vec::new();
            if prop_needs_fix {
                if let Some(ref cur) = current_property_dir {
                    notes.push(format!("property-dir: {}", cur));
                }
            } else if let Some(ref cur) = current_property_dir {
                notes.push(format!("property-dir OK: {}", cur));
            } else {
                notes.push("No property-dir param in web.xml".to_string());
            }
            if !req_enc_ok {
                notes.push(format!(
                    "request-character-encoding: {}",
                    req_enc.as_deref().unwrap_or("missing (expected MS932)")
                ));
            }
            if !res_enc_ok {
                notes.push(format!(
                    "response-character-encoding: {}",
                    res_enc.as_deref().unwrap_or("missing (expected MS932)")
                ));
            }
            let detail = notes.join("; ");
            WebConfigFileStatus {
                found: true,
                path: Some(format_display_windows_path(p)),
                expected_path: exp_webxml_path,
                needs_fix,
                status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
                detail,
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_webxml_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "web.xml not found".to_string(),
        },
    };

    // 5. propertie.location
    let proploc_pb = find_propertie_location_file(base_proj);
    let mut current_propertie_location = None;
    let propertie_location = match proploc_pb {
        Some(ref p) => {
            let (needs_fix, cur_val, detail) =
                check_propertie_location_needs_fix(p, &actual_props_dir_slash);
            current_propertie_location = cur_val;
            WebConfigFileStatus {
                found: true,
                path: Some(format_display_windows_path(p)),
                expected_path: exp_proploc_path,
                needs_fix,
                status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
                detail,
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_proploc_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "propertie.location not found".to_string(),
        },
    };

    // 6. .classpath
    let all_lib_jars = list_web_lib_jars(base_proj);
    let web_lib_jar_count = all_lib_jars.len();
    let cp_pb = base_proj.join(".classpath");
    let mut current_tomcat_runtime = None;
    let mut missing_lib_jars = Vec::new();
    let mut has_web_app_container = false;
    let classpath_file = if cp_pb.is_file() {
        let (cur_rt, existing_refs, has_ext_tc, web_app_con) =
            parse_classpath_tomcat_and_libs(&cp_pb);
        has_web_app_container = web_app_con;
        current_tomcat_runtime = cur_rt.clone();
        for jar in &all_lib_jars {
            let full_rel_lower = format!("{}/{}", web_lib_rel.to_lowercase(), jar.to_lowercase());
            let jar_lower = jar.to_lowercase();
            if !existing_refs.contains(&full_rel_lower) && !existing_refs.contains(&jar_lower) {
                missing_lib_jars.push(jar.clone());
            }
        }
        let needs_fix = has_ext_tc;
        let libs_summary = if has_web_app_container {
            format!(
                "{} JAR(s) via Web App Libraries container",
                web_lib_jar_count
            )
        } else {
            format!("{} JAR(s) in WEB-INF/lib", web_lib_jar_count)
        };
        let detail = if needs_fix {
            format!(
                "Tomcat: {} | {}",
                cur_rt.as_deref().unwrap_or("(none)"),
                libs_summary
            )
        } else {
            format!(
                "Tomcat runtime (manual review): {} | {}",
                cur_rt.as_deref().unwrap_or("(none)"),
                libs_summary
            )
        };
        WebConfigFileStatus {
            found: true,
            path: Some(format_display_windows_path(&cp_pb)),
            expected_path: exp_cp_path,
            needs_fix,
            status: if needs_fix { "NEEDS FIX" } else { "OK" }.to_string(),
            detail,
        }
    } else {
        WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: exp_cp_path,
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: ".classpath not found".to_string(),
        }
    };

    // 7. stclibApp.log (stcApplog)
    let (applog_found_pb, applog_exp_pb) = find_stclib_app_log_file(base_proj, log4j_pb.as_deref());
    let stclib_app_log = match applog_found_pb {
        Some(ref p) => {
            let size_str = fs::metadata(p)
                .map(|m| format_file_size(m.len()))
                .unwrap_or_else(|_| "unknown size".to_string());
            let disp = format_display_windows_path(p);
            WebConfigFileStatus {
                found: true,
                path: Some(disp.clone()),
                expected_path: disp,
                needs_fix: false,
                status: "OK".to_string(),
                detail: format!("stclibApp.log ({})", size_str),
            }
        }
        None => WebConfigFileStatus {
            found: false,
            path: None,
            expected_path: format_display_windows_path(&applog_exp_pb),
            needs_fix: false,
            status: "MISSING".to_string(),
            detail: "stclibApp.log not found".to_string(),
        },
    };

    let git_branch = detect_git_branch(base_proj);
    let portal_files = inspect_portal_files(base_proj, &default_portal_domain);
    let portal_java_runtime = inspect_portal_java_runtime(base_proj, &portal_files);
    let runtime_config_checks = inspect_properties_runtime(
        base_proj,
        &actual_props_dir_slash,
        current_property_dir.as_deref(),
        detected_tomcat_path.as_deref(),
    );

    WebProjectInspection {
        is_valid_directory: true,
        project_path: display_proj,
        project_name,
        git_branch,
        portal_files,
        portal_java_runtime,
        runtime_config_checks,
        expected_properties_dir: actual_props_dir_slash,
        expected_log_dir,
        expected_web_lib_rel: web_lib_rel,
        web_lib_jar_count,
        missing_lib_jars,
        has_web_app_container,
        detected_tomcat_path,
        derived_tomcat_runtime,
        default_db_host,
        default_db_name,
        default_db_user,
        default_db_password,
        default_portal_context_path,
        default_portal_domain,
        current_portal_context_path,
        current_portal_domain,
        current_property_dir,
        current_propertie_location,
        current_tomcat_runtime,
        database_properties,
        ssoclient_properties,
        stcliblog4j_properties,
        web_xml,
        propertie_location,
        classpath_file,
        stclib_app_log,
        error_message: None,
    }
}

fn write_preserved_text(path: &Path, text: &str, encoding: TextEncoding) -> Result<(), String> {
    let encoded = encode_text(text, encoding)
        .map_err(|e| format!("Failed to encode '{}': {}", path.display(), e))?;
    super::config_backup::capture(path)?;
    fs::write(path, encoded).map_err(|e| format!("Failed to write '{}': {}", path.display(), e))
}

fn update_database_properties_file(
    db_file: &Path,
    db_host: &str,
    db_name: &str,
    db_user: &str,
    db_password: &str,
) -> Result<bool, String> {
    let bytes =
        fs::read(db_file).map_err(|e| format!("Failed to read '{}': {}", db_file.display(), e))?;
    let (content, orig_encoding) = detect_and_decode_text(&bytes);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');

    let (host_only, inst_opt) = split_server_host_and_instance(db_host);
    let content_lower = content.to_lowercase();
    let has_split_port = content_lower.contains("port=") || content_lower.contains("port,");
    let mut out_lines = Vec::new();
    let mut changed = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            out_lines.push(raw_line.to_string());
            continue;
        }
        if let Some((key_raw, sep, val_part)) = split_property_key_value(raw_line) {
            let key_trim = key_raw.trim();
            let key_lower = key_trim.to_lowercase();
            let val_raw = val_part.trim();
            let is_csv = sep == ',';
            let val_decoded = if is_csv {
                val_raw.replace("\\\\", "\\")
            } else {
                unescape_java_property_value(val_raw)
            };

            let desired: Option<String> = if is_db_url_key(&key_lower) {
                Some(rewrite_jdbc_url(&val_decoded, db_host, db_name, !is_csv))
            } else if is_db_host_key(&key_lower) {
                let target_h = if inst_opt.is_some() && has_split_port {
                    host_only
                } else {
                    db_host
                };
                if is_csv {
                    Some(target_h.trim().replace('/', "\\"))
                } else {
                    Some(escape_properties_host_backslashes(target_h))
                }
            } else if is_db_port_or_instance_key(&key_lower) {
                inst_opt.map(|inst| {
                    if is_csv {
                        inst.trim().to_string()
                    } else {
                        escape_properties_value(inst)
                    }
                })
            } else if is_db_name_key(&key_lower) {
                Some(escape_properties_value(db_name.trim()))
            } else if is_db_user_key(&key_lower) {
                Some(escape_properties_value(db_user.trim()))
            } else if is_db_password_key(&key_lower) {
                Some(escape_properties_value(db_password))
            } else {
                None
            };

            if let Some(new_val) = desired {
                if val_raw != new_val {
                    changed = true;
                    out_lines.push(format!("{}{}{}", key_raw, sep, new_val));
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if changed {
        let mut final_text = out_lines.join(line_ending);
        if trailing_newline {
            final_text.push_str(line_ending);
        }
        write_preserved_text(db_file, &final_text, orig_encoding)?;
    }

    Ok(changed)
}

fn update_ssoclient_properties_file(
    sso_file: &Path,
    _portal_context_path: &str,
    portal_domain: &str,
) -> Result<bool, String> {
    let bytes = fs::read(sso_file)
        .map_err(|e| format!("Failed to read '{}': {}", sso_file.display(), e))?;
    let (content, orig_encoding) = detect_and_decode_text(&bytes);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');

    let clean_domain = portal_domain.trim().trim_end_matches('/').to_string();

    let mut out_lines = Vec::new();
    let mut changed = false;
    let mut saw_dom = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            out_lines.push(raw_line.to_string());
            continue;
        }
        let split_res = split_property_key_value(raw_line).or_else(|| {
            raw_line
                .find(':')
                .map(|idx| (&raw_line[..idx], ':', &raw_line[idx + 1..]))
        });
        if let Some((key_raw, sep, val_part)) = split_res {
            let key_lower = key_raw.trim().to_lowercase();
            let val_raw = val_part.trim();
            let val_decoded = if sep == ',' {
                val_raw.replace("\\\\", "\\")
            } else {
                unescape_java_property_value(val_raw)
            };
            if key_lower == "portaldomain" {
                saw_dom = true;
                if val_decoded.trim() != clean_domain || val_raw != clean_domain {
                    changed = true;
                    let new_v = if sep == ',' {
                        clean_domain.clone()
                    } else {
                        escape_properties_value(&clean_domain)
                    };
                    out_lines.push(format!("{}{}{}", key_raw, sep, new_v));
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if !saw_dom {
        changed = true;
        out_lines.push(format!(
            "PortalDomain={}",
            escape_properties_value(&clean_domain)
        ));
    }

    if changed {
        let mut final_text = out_lines.join(line_ending);
        if trailing_newline || !final_text.ends_with(line_ending) {
            final_text.push_str(line_ending);
        }
        write_preserved_text(sso_file, &final_text, orig_encoding)?;
    }

    Ok(changed)
}

fn map_appender_log_filename(appender_name: &str, existing_path: &str) -> String {
    let fname_existing = existing_path
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if fname_existing.to_lowercase().ends_with(".log") {
        return fname_existing;
    }

    let low = appender_name.to_lowercase();
    if low.contains("stclibsys") {
        "stclibSys.log".to_string()
    } else if low.contains("stclibapp") {
        "stclibApp.log".to_string()
    } else if low.contains("batch") {
        "batch.log".to_string()
    } else {
        "stclib.log".to_string()
    }
}

fn update_stcliblog4j_properties_file(
    log4j_file: &Path,
    target_log_dir: &str,
) -> Result<(bool, Vec<String>), String> {
    let bytes = fs::read(log4j_file)
        .map_err(|e| format!("Failed to read '{}': {}", log4j_file.display(), e))?;
    let (content, orig_encoding) = detect_and_decode_text(&bytes);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');

    let mut out_lines = Vec::new();
    let mut changed = false;
    let mut updated_logs = Vec::new();
    let local_log_dir = normalize_slash_trim(target_log_dir);

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            out_lines.push(raw_line.to_string());
            continue;
        }
        if let Some(eq_idx) = raw_line.find('=') {
            let key_part = &raw_line[..eq_idx];
            let key_trim = key_part.trim();
            let key_lower = key_trim.to_lowercase();
            let val_part = &raw_line[eq_idx + 1..];
            let val_trim = val_part.trim();

            if key_lower.starts_with("log4j.appender.") && key_lower.ends_with(".file") {
                let mid = &key_trim["log4j.appender.".len()..key_trim.len() - ".File".len()];
                let decoded_val = unescape_java_property_value(val_trim);
                let log_fname = map_appender_log_filename(mid, &decoded_val);
                let desired = escape_properties_value(&format!("{}/{}", local_log_dir, log_fname));
                let lead_space = if val_part.starts_with(' ') { " " } else { "" };
                if val_trim != desired {
                    changed = true;
                    out_lines.push(format!("{}={}{}", key_part, lead_space, desired));
                    updated_logs.push(log_fname);
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if changed {
        let mut final_text = out_lines.join(line_ending);
        if trailing_newline {
            final_text.push_str(line_ending);
        }
        write_preserved_text(log4j_file, &final_text, orig_encoding)?;
    }

    Ok((changed, updated_logs))
}

fn ensure_web_xml_tag_ms932(content: &str, tag: &str, line_ending: &str) -> (String, bool) {
    let comments = xml_comment_ranges(content);
    let open_lower = format!("<{}>", tag.to_lowercase());
    let close_lower = format!("</{}>", tag.to_lowercase());
    if let Some(open_pos) = find_uncommented_ascii_icase(content, &open_lower, 0, &comments) {
        let val_start = open_pos + open_lower.len();
        if let Some(val_end) =
            find_uncommented_ascii_icase(content, &close_lower, val_start, &comments)
        {
            let cur = content[val_start..val_end].trim();
            if cur.eq_ignore_ascii_case("MS932") {
                return (content.to_string(), false);
            }
            let mut updated =
                String::with_capacity(content.len() + "MS932".len());
            updated.push_str(&content[..val_start]);
            updated.push_str("MS932");
            updated.push_str(&content[val_end..]);
            return (updated, true);
        }
    }
    let mut last_close = None;
    let mut cursor = 0usize;
    while let Some(pos) = find_uncommented_ascii_icase(content, "</web-app>", cursor, &comments) {
        last_close = Some(pos);
        cursor = pos + "</web-app>".len();
    }
    if let Some(close_pos) = last_close {
        let mut updated = String::with_capacity(content.len() + 64);
        updated.push_str(&content[..close_pos]);
        if !updated.is_empty() && !updated.ends_with('\n') && !updated.ends_with('\r') {
            updated.push_str(line_ending);
        }
        updated.push_str(&format!("    <{0}>MS932</{0}>{1}", tag, line_ending));
        updated.push_str(&content[close_pos..]);
        return (updated, true);
    }
    (content.to_string(), false)
}

fn update_web_xml_property_dir(
    web_xml_file: &Path,
    target_property_dir: &str,
) -> Result<bool, String> {
    let bytes = fs::read(web_xml_file)
        .map_err(|e| format!("Failed to read '{}': {}", web_xml_file.display(), e))?;
    let (content, detected_enc) = detect_and_decode_text(&bytes);
    let target_enc = detect_xml_declared_encoding(&content, detected_enc);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let clean_prop_dir = normalize_slash_trim(target_property_dir);
    let comments = xml_comment_ranges(&content);

    let mut out = String::with_capacity(content.len() + 128);
    let mut cursor = 0usize;
    let mut changed = false;

    while let Some(pos) =
        find_uncommented_ascii_icase(&content, "property-dir", cursor, &comments)
    {
        let before = &content[..pos];
        let after = &content[pos + "property-dir".len()..];
        let is_param_name = before.trim_end().ends_with('>')
            && after.trim_start().len() >= "</param-name>".len()
            && after.trim_start()[.."</param-name>".len()].eq_ignore_ascii_case("</param-name>");
        if is_param_name {
            if let Some(val_tag) = find_uncommented_ascii_icase(
                &content,
                "<param-value>",
                pos + "property-dir".len(),
                &comments,
            ) {
                let val_start = val_tag + "<param-value>".len();
                if let Some(val_end) =
                    find_uncommented_ascii_icase(&content, "</param-value>", val_start, &comments)
                {
                    let current_val = content[val_start..val_end].trim();
                    out.push_str(&content[cursor..val_start]);
                    if normalize_slash_trim(current_val) != clean_prop_dir {
                        changed = true;
                        out.push_str(&clean_prop_dir);
                    } else {
                        out.push_str(&content[val_start..val_end]);
                    }
                    cursor = val_end;
                    continue;
                }
            }
        }
        out.push_str(&content[cursor..pos + "property-dir".len()]);
        cursor = pos + "property-dir".len();
    }
    out.push_str(&content[cursor..]);

    let (out, req_changed) =
        ensure_web_xml_tag_ms932(&out, "request-character-encoding", line_ending);
    let (out, res_changed) =
        ensure_web_xml_tag_ms932(&out, "response-character-encoding", line_ending);
    changed = changed || req_changed || res_changed;

    if changed {
        write_preserved_text(web_xml_file, &out, target_enc)?;
    }

    Ok(changed)
}

fn update_propertie_location_file(
    prop_loc_file: &Path,
    expected_props_dir_slash: &str,
) -> Result<bool, String> {
    let bytes = fs::read(prop_loc_file)
        .map_err(|e| format!("Failed to read '{}': {}", prop_loc_file.display(), e))?;
    let (content, orig_encoding) = detect_and_decode_text(&bytes);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');

    let desired_win = expected_props_dir_slash.trim().replace('/', "\\");
    let expected_norm = normalize_slash_trim(expected_props_dir_slash).to_lowercase();

    let mut out_lines = Vec::new();
    let mut changed = false;
    let mut replaced_first = false;

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if !replaced_first
            && !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && !trimmed.starts_with('!')
        {
            replaced_first = true;
            if normalize_slash_trim(trimmed).to_lowercase() != expected_norm {
                changed = true;
                out_lines.push(desired_win.clone());
                continue;
            }
        }
        out_lines.push(raw_line.to_string());
    }

    if !replaced_first {
        changed = true;
        out_lines.push(desired_win);
    }

    if changed {
        let mut final_text = out_lines.join(line_ending);
        if trailing_newline || !final_text.ends_with(line_ending) {
            final_text.push_str(line_ending);
        }
        write_preserved_text(prop_loc_file, &final_text, orig_encoding)?;
    }

    Ok(changed)
}

fn update_classpath_file(
    cp_file: &Path,
    base_proj: &Path,
    tomcat_root: Option<&str>,
    _target_runtime_name: &str,
    sync_web_lib_jars: bool,
) -> Result<(bool, usize), String> {
    let bytes =
        fs::read(cp_file).map_err(|e| format!("Failed to read '{}': {}", cp_file.display(), e))?;
    let (content, detected_enc) = detect_and_decode_text(&bytes);
    let target_enc = detect_xml_declared_encoding(&content, detected_enc);
    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let trailing_newline = content.ends_with('\n');

    let web_rel_prefix = detect_web_rel_prefix(base_proj);
    let web_lib_rel = format!("{}/WEB-INF/lib", web_rel_prefix);
    let all_jars = list_web_lib_jars(base_proj);

    let mut out_lines = Vec::new();
    let mut changed = false;
    let mut existing_refs = HashSet::new();
    let clean_tomcat_slash = tomcat_root
        .map(|s| normalize_slash_trim(s))
        .filter(|s| !s.is_empty());

    for raw_line in content.lines() {
        let mut line = raw_line.to_string();
        if let Some(p_idx) = raw_line.find("path=\"") {
            let start_q = p_idx + "path=\"".len();
            if let Some(end_rel) = raw_line[start_q..].find('"') {
                let old_path = &raw_line[start_q..start_q + end_rel];
                if raw_line.contains("kind=\"lib\"") {
                    let old_norm = old_path.replace('\\', "/").to_lowercase();
                    if old_norm.contains("tomcat") && Path::new(old_path).is_absolute() {
                        if let (Some(tc_slash), Some(jar_fname)) = (
                            clean_tomcat_slash.as_deref(),
                            Path::new(old_path).file_name().and_then(|n| n.to_str()),
                        ) {
                            let local_tc_jar = Path::new(tc_slash).join("lib").join(jar_fname);
                            if local_tc_jar.is_file() {
                                let desired_jar = format!("{}/lib/{}", tc_slash, jar_fname);
                                if old_path.replace('\\', "/") != desired_jar {
                                    line = format!(
                                        "{}{}{}",
                                        &raw_line[..start_q],
                                        desired_jar,
                                        &raw_line[start_q + end_rel..]
                                    );
                                    changed = true;
                                }
                            }
                        }
                    }
                    existing_refs.insert(old_norm.clone());
                    if let Some(fname) = Path::new(&old_norm).file_name().and_then(|n| n.to_str()) {
                        existing_refs.insert(fname.to_string());
                    }
                }
            }
        }
        out_lines.push(line);
    }

    let mut additions = Vec::new();

    let mut added_jars_count = 0usize;
    if sync_web_lib_jars {
        for jar in &all_jars {
            let rel_jar = format!("{}/{}", web_lib_rel, jar);
            let rel_lower = rel_jar.to_lowercase();
            let jar_lower = jar.to_lowercase();
            if !existing_refs.contains(&rel_lower) && !existing_refs.contains(&jar_lower) {
                existing_refs.insert(rel_lower);
                existing_refs.insert(jar_lower);
                additions.push(format!(
                    "\t<classpathentry kind=\"lib\" path=\"{}\"/>",
                    rel_jar
                ));
                added_jars_count += 1;
                changed = true;
            }
        }
    }

    if base_proj
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
        .contains("portal")
        && !content.contains("org.eclipse.jst.j2ee.internal.module.container")
    {
        additions.push("\t<classpathentry kind=\"con\" path=\"org.eclipse.jst.j2ee.internal.module.container\"/>".to_string());
        changed = true;
    }
    if !additions.is_empty() {
        if let Some(close_idx) = out_lines
            .iter()
            .rposition(|l| l.trim().eq_ignore_ascii_case("</classpath>"))
        {
            for (offset, entry) in additions.into_iter().enumerate() {
                out_lines.insert(close_idx + offset, entry);
            }
        } else {
            out_lines.extend(additions);
        }
    }

    if changed {
        let mut final_text = out_lines.join(line_ending);
        if trailing_newline || !final_text.ends_with(line_ending) {
            final_text.push_str(line_ending);
        }
        write_preserved_text(cp_file, &final_text, target_enc)?;
    }

    Ok((changed, added_jars_count))
}

/// Apply selected or all Web Dev Auto Config transformations cleanly while saving user defaults.
pub fn run_web_auto_config(req: WebAutoConfigRequest) -> Result<WebAutoConfigResult, String> {
    let before = inspect_web_project(&req.project_path);
    if !before.is_valid_directory {
        return Err(format!(
            "Project directory does not exist: {}",
            req.project_path
        ));
    }

    let db_host = req
        .db_host
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&before.default_db_host)
        .to_string();
    let db_name = req
        .db_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&before.default_db_name)
        .to_string();
    let db_user = req
        .db_user
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&before.default_db_user)
        .to_string();
    let db_password = req
        .db_password
        .as_deref()
        .unwrap_or(&before.default_db_password)
        .to_string();
    let portal_context_path = before
        .current_portal_context_path
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let portal_domain = req
        .portal_domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&before.default_portal_domain)
        .to_string();
    let tomcat_root = req
        .tomcat_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| before.detected_tomcat_path.clone());
    let tomcat_runtime = req
        .tomcat_runtime_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| derive_eclipse_tomcat_runtime_name(tomcat_root.as_deref()));
    let log_dir_target = req
        .log_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(normalize_slash_trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| before.expected_log_dir.clone());
    let property_dir = req
        .property_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| before.expected_properties_dir.clone());
    let propertie_location_dir = req
        .propertie_location_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| property_dir.clone());
    let sync_web_lib_jars = req.sync_web_lib_jars.unwrap_or(false)
        || before.project_name.to_lowercase().contains("portal");
    let target_key = req
        .target_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(t) = target_key {
        let valid = matches!(
            t,
            "database_properties"
                | "ssoclient_properties"
                | "stcliblog4j_properties"
                | "web_xml"
                | "propertie_location"
                | "classpath_file"
        );
        let portal_target = t
            .strip_prefix("portal_")
            .and_then(|index| index.parse::<usize>().ok());
        let valid_portal = portal_target
            .map(|index| index < before.portal_files.len())
            .unwrap_or(false);
        if !valid && !valid_portal {
            return Err(format!("Unsupported Auto Config target: {}", t));
        }
    }
    let should_run = |key: &str| target_key.map(|t| t == key).unwrap_or(true);
    let configures_java = before.project_name.to_lowercase().contains("portal")
        && before.portal_files.iter().enumerate().any(|(index, file)| {
            should_run(&format!("portal_{}", index))
                && file.found
                && file
                    .path
                    .as_ref()
                    .map(|path| path.to_lowercase().ends_with(".java"))
                    .unwrap_or(false)
        });
    let java_source = if configures_java {
        let value = req.java_source_host.as_deref().unwrap_or("").trim();
        let value = value
            .strip_prefix("http://")
            .or_else(|| value.strip_prefix("https://"))
            .unwrap_or(value);
        if value.is_empty()
            || !value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
            || tauri::Url::parse(&format!("http://{}", value)).is_err()
        {
            return Err("Enter the source IP/hostname, optionally followed by :port, for portal Java URL replacement.".to_string());
        }
        Some(value.to_string())
    } else {
        None
    };
    let java_domain = if configures_java {
        let root = tomcat_root
            .as_deref()
            .ok_or("Select Apache Tomcat before configuring portal Java URLs.")?;
        crate::modules::tomcat_manager::inspect_tomcat_config(Some(root), None)
            .configured_url
            .ok_or("Tomcat URL is unavailable.")?
    } else {
        portal_domain.clone()
    };

    #[cfg(not(test))]
    let _ = crate::modules::settings::save_web_defaults(
        if should_run("database_properties") {
            Some(&db_host)
        } else {
            None
        },
        if should_run("database_properties") {
            Some(&db_name)
        } else {
            None
        },
        if should_run("database_properties") {
            Some(&db_user)
        } else {
            None
        },
        if should_run("database_properties") {
            Some(&db_password)
        } else {
            None
        },
        if should_run("ssoclient_properties") {
            Some(&portal_domain)
        } else {
            None
        },
        if should_run("classpath_file") {
            tomcat_root.as_deref()
        } else {
            None
        },
        if should_run("classpath_file") {
            Some(&tomcat_runtime)
        } else {
            None
        },
    );

    let base_proj = Path::new(&before.project_path);

    let mut updated_files = Vec::new();
    let mut skipped_files = Vec::new();
    let mut changes = Vec::new();

    // Ensure local log/ directory exists when log4j is present
    if should_run("stcliblog4j_properties") && before.stcliblog4j_properties.found {
        let log_dir_pb = PathBuf::from(log_dir_target.replace('/', "\\"));
        if !log_dir_pb.exists() {
            let _ = fs::create_dir_all(&log_dir_pb);
        }
    }

    // 1. database.properties
    if should_run("database_properties") {
        if let Some(ref p) = before.database_properties.path {
            if update_database_properties_file(
                Path::new(p),
                &db_host,
                &db_name,
                &db_user,
                &db_password,
            )? {
                updated_files.push("database.properties".to_string());
                changes.push(format!(
                    "database.properties -> {} / {} ({})",
                    db_host, db_name, db_user
                ));
            }
        } else {
            skipped_files.push("database.properties".to_string());
        }
    }

    // 2. ssoclient.properties
    if should_run("ssoclient_properties") {
        if let Some(ref p) = before.ssoclient_properties.path {
            if update_ssoclient_properties_file(Path::new(p), &portal_context_path, &portal_domain)?
            {
                updated_files.push("ssoclient.properties".to_string());
                changes.push(format!(
                    "ssoclient.properties -> PortalDomain={}",
                    portal_domain.trim_end_matches('/')
                ));
            }
        } else {
            skipped_files.push("ssoclient.properties".to_string());
        }
    }

    // 3. stcliblog4j.properties
    if should_run("stcliblog4j_properties") {
        if let Some(ref p) = before.stcliblog4j_properties.path {
            let (changed, logs) =
                update_stcliblog4j_properties_file(Path::new(p), &log_dir_target)?;
            if changed {
                updated_files.push("stcliblog4j.properties".to_string());
                changes.push(format!(
                    "stcliblog4j.properties -> {}/ ({})",
                    log_dir_target,
                    logs.join(", ")
                ));
            }
        } else {
            skipped_files.push("stcliblog4j.properties".to_string());
        }
    }

    // 4. web.xml
    if should_run("web_xml") {
        if let Some(ref p) = before.web_xml.path {
            if update_web_xml_property_dir(Path::new(p), &property_dir)? {
                updated_files.push("web.xml".to_string());
                changes.push(format!(
                    "web.xml property-dir -> {}",
                    normalize_slash_trim(&property_dir)
                ));
            }
        } else {
            skipped_files.push("web.xml".to_string());
        }
    }

    // 5. propertie.location
    if should_run("propertie_location") {
        if let Some(ref p) = before.propertie_location.path {
            if update_propertie_location_file(Path::new(p), &propertie_location_dir)? {
                updated_files.push("propertie.location".to_string());
                changes.push(format!(
                    "propertie.location -> {}",
                    propertie_location_dir.replace('/', "\\")
                ));
            }
        } else {
            skipped_files.push("propertie.location".to_string());
        }
    }

    // Keep an existing deployed location resource aligned with the source configuration.
    if should_run("propertie_location") || should_run("web_xml") {
        let deployed = detect_web_dir(Path::new(&before.project_path))
            .join("WEB-INF/classes/propertie.location");
        if deployed.is_file() && update_propertie_location_file(&deployed, &property_dir)? {
            updated_files.push("WEB-INF/classes/propertie.location".to_string());
            changes.push(format!("Deployed properties location -> {}", property_dir));
        }
    }

    // 6. .classpath
    if should_run("classpath_file") {
        if let Some(ref p) = before.classpath_file.path {
            let (changed, added_jars) = update_classpath_file(
                Path::new(p),
                base_proj,
                tomcat_root.as_deref(),
                &tomcat_runtime,
                sync_web_lib_jars,
            )?;
            if changed {
                updated_files.push(".classpath".to_string());
                let detail_msg = if added_jars > 0 {
                    format!(
                        ".classpath -> Tomcat '{}', added {} WEB-INF/lib JAR(s)",
                        tomcat_runtime, added_jars
                    )
                } else {
                    format!(".classpath -> Tomcat '{}'", tomcat_runtime)
                };
                changes.push(detail_msg);
            }
        } else {
            skipped_files.push(".classpath".to_string());
        }
    }

    if before.project_name.to_lowercase().contains("portal") {
        for (index, status) in before.portal_files.iter().enumerate() {
            if !should_run(&format!("portal_{}", index)) {
                continue;
            }
            if let Some(path) = &status.path {
                let path = Path::new(path);
                let bytes = fs::read(path).map_err(|e| e.to_string())?;
                let (content, encoding) = detect_and_decode_text(&bytes);
                let updated = if path.extension().and_then(|ext| ext.to_str()) == Some("java") {
                    configure_portal_text_with_source(
                        path,
                        &content,
                        &java_domain,
                        java_source.as_deref(),
                    )
                } else {
                    configure_portal_text(path, &content, &portal_domain)
                };
                if updated != content {
                    write_preserved_text(path, &updated, encoding)?;
                    updated_files.push(path.file_name().unwrap().to_string_lossy().into_owned());
                    changes.push(format!("Portal configuration updated: {}", path.display()));
                }
            }
        }
    }

    // 7. Create/Update Tomcat Context XML (conf/Catalina/<host>/<context>.xml) on full Auto Config
    if target_key.is_none() {
        if let Some(ref tc_root) = tomcat_root {
            match crate::modules::tomcat_manager::ensure_tomcat_context_for_project_with_status(
                tc_root,
                &before.project_path,
                Some(&portal_context_path),
            ) {
                Ok((changed, ctx_msg)) => {
                    if changed {
                        updated_files.push("Tomcat Context".to_string());
                        changes.push(ctx_msg);
                    }
                }
                Err(e) => {
                    changes.push(format!("Tomcat Context skipped: {}", e));
                }
            }
        }
    }

    let mut compile_failed = false;
    let should_compile = req.auto_compile.unwrap_or(true);
    if configures_java && target_key.is_none() && should_compile {
        let selected_files: Vec<_> = before
            .portal_files
            .iter()
            .enumerate()
            .filter(|(index, _)| should_run(&format!("portal_{}", index)))
            .map(|(_, file)| file.clone())
            .collect();
        match compile_portal_targets(
            Path::new(&before.project_path),
            &selected_files,
            tomcat_root.as_deref(),
        ) {
            Ok(count) if count > 0 => {
                updated_files.push("Compiled Java classes".to_string());
                changes.push(format!(
                    "Compiled {} class file(s) into WEB-INF/classes.",
                    count
                ));
            }
            Ok(_) => {}
            Err(error) => {
                compile_failed = true;
                changes.push(format!("COMPILE ERROR: {}", error));
            }
        }
    }
    let inspection = inspect_web_project(&before.project_path);
    let scope = match target_key {
        None => "All config".to_string(),
        Some("database_properties") => "database.properties".to_string(),
        Some("ssoclient_properties") => "ssoclient.properties".to_string(),
        Some("stcliblog4j_properties") => "stcliblog4j.properties".to_string(),
        Some("web_xml") => "web.xml".to_string(),
        Some("propertie_location") => "propertie.location".to_string(),
        Some("classpath_file") => ".classpath".to_string(),
        Some(key) => key
            .strip_prefix("portal_")
            .and_then(|index| index.parse::<usize>().ok())
            .and_then(|index| before.portal_files.get(index))
            .and_then(|file| Path::new(&file.expected_path).file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| key.to_string()),
    };
    let mut message = if changes.is_empty() {
        format!("{} is already up to date.", scope)
    } else {
        format!("{} updated:\n- {}", scope, changes.join("\n- "))
    };
    if !skipped_files.is_empty() {
        message.push_str(&format!("\nMissing files: {}", skipped_files.join(", ")));
    }

    Ok(WebAutoConfigResult {
        success: !compile_failed,
        updated_files,
        skipped_files,
        changes,
        message,
        inspection,
    })
}

/// Compile a single portal Java target file into WEB-INF/classes.
pub fn compile_portal_java_file(
    project_path: &str,
    target_key: &str,
    tomcat_root: Option<&str>,
) -> Result<WebAutoConfigResult, String> {
    let before = inspect_web_project(project_path);
    if !before.is_valid_directory {
        return Err(format!(
            "Project directory does not exist: {}",
            project_path
        ));
    }

    let index = target_key
        .trim()
        .strip_prefix("portal_")
        .and_then(|idx| idx.parse::<usize>().ok())
        .ok_or_else(|| format!("Invalid portal Java target: {}", target_key))?;
    let file = before
        .portal_files
        .get(index)
        .cloned()
        .ok_or_else(|| format!("Portal Java target not found: {}", target_key))?;
    if !file.found {
        return Err("Target Java file was not found.".to_string());
    }

    let resolved_tc = tomcat_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| before.detected_tomcat_path.clone());

    let file_name = Path::new(file.path.as_deref().unwrap_or(&file.expected_path))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| target_key.to_string());

    let mut updated_files = Vec::new();
    let mut changes = Vec::new();
    let mut compile_failed = false;

    match compile_portal_targets(
        Path::new(&before.project_path),
        &[file],
        resolved_tc.as_deref(),
    ) {
        Ok(count) if count > 0 => {
            updated_files.push(file_name.clone());
            changes.push(format!(
                "Compiled {} ({} class file(s) into WEB-INF/classes).",
                file_name, count
            ));
        }
        Ok(_) => {
            changes.push(format!("No class files generated for {}.", file_name));
        }
        Err(error) => {
            compile_failed = true;
            changes.push(format!("COMPILE ERROR ({}): {}", file_name, error));
        }
    }

    let inspection = inspect_web_project(&before.project_path);
    let message = changes.join("\n");

    Ok(WebAutoConfigResult {
        success: !compile_failed,
        updated_files,
        skipped_files: Vec::new(),
        changes,
        message,
        inspection,
    })
}

pub(crate) fn configure_portal_text(path: &Path, content: &str, domain: &str) -> String {
    configure_portal_text_with_source(path, content, domain, None)
}

fn configure_portal_text_with_source(
    path: &Path,
    content: &str,
    domain: &str,
    source: Option<&str>,
) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name == ".project" {
        if content.contains("org.eclipse.wst.jsdt.core.jsNature") {
            return content.to_string();
        }
        return content.replace(
            "</natures>",
            "\t<nature>org.eclipse.wst.jsdt.core.jsNature</nature>\n\t</natures>",
        );
    }
    if name == "ssoserver.properties" {
        let mut found = false;
        let mut result = String::new();
        for line in content.split_inclusive('\n') {
            if line.trim_start().starts_with("SsoServerUrl=") {
                found = true;
                result.push_str(&format!(
                    "SsoServerUrl={}{}",
                    domain.trim_end_matches('/'),
                    if line.ends_with("\r\n") {
                        "\r\n"
                    } else if line.ends_with('\n') {
                        "\n"
                    } else {
                        ""
                    }
                ));
            } else {
                result.push_str(line);
            }
        }
        if !found {
            result.push_str(&format!(
                "\nSsoServerUrl={}\n",
                domain.trim_end_matches('/')
            ));
        }
        return result;
    }
    let authority = domain
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let authority = authority.replace('\\', "\\\\").replace('"', "\\\"");
    // Protect comments, SQL construction and unrelated Java statements from URL rewrites.
    let mut protected = Vec::new();
    let mut block_comment = false;
    let mut result = String::new();
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let comment = block_comment || trimmed.starts_with("//") || trimmed.starts_with("/*");
        if trimmed.starts_with("/*") {
            block_comment = true;
        }
        if block_comment && trimmed.contains("*/") {
            block_comment = false;
        }
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        let url_statement = if name.eq_ignore_ascii_case("CreateUserAllUrlDao.java") {
            ["Stringdomainurl=", "Stringurltx=", "domainurl=", "urltx="]
                .iter()
                .any(|prefix| compact.starts_with(prefix))
        } else {
            compact.contains(".setUrl(")
                && [
                    "resultSet.getString(\"URL\")",
                    "resultSet.getString(\"URL_TX\")",
                    "outputRowBean.getUrl()",
                    "daoOutputMenuItemBean.getUrl()",
                ]
                .iter()
                .any(|expr| compact.contains(expr))
        };
        if comment || !url_statement {
            let marker = format!("\u{0}PORTAL_PROTECTED_{}\u{0}", protected.len());
            result.push_str(&marker);
            if line.ends_with('\n') {
                result.push('\n');
            }
            protected.push((marker, line.trim_end_matches('\n').to_string()));
        } else {
            result.push_str(line);
        }
    }
    // Retarget URL rewrites only in the eligible statements kept above.
    // Without user input (Tomcat URL save), preserve each existing source host.
    for method in [".replaceAll(", ".replace("] {
        let mut offset = 0;
        while let Some(relative) = result[offset..].find(method) {
            let start = offset + relative;
            let tail = start + method.len();
            let Some(first) = result[tail..].find('"').map(|i| tail + i) else {
                break;
            };
            let Some(first_end) = result[first + 1..].find('"').map(|i| first + 1 + i) else {
                break;
            };
            let Some(second) = result[first_end + 1..].find('"').map(|i| first_end + 1 + i) else {
                break;
            };
            let Some(second_end) = result[second + 1..].find('"').map(|i| second + 1 + i) else {
                break;
            };
            let original_source = &result[first + 1..first_end];
            // Do not touch unrelated String replacements such as slash cleanup.
            if result[tail..first].trim().is_empty()
                && result[first_end + 1..second].trim() == ","
                && !original_source.is_empty()
                && original_source
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
            {
                let replacement = format!(
                    ".replace(\"{}\", \"{}\"",
                    source.unwrap_or(original_source),
                    authority
                );
                result.replace_range(start..second_end + 1, &replacement);
                offset = start + replacement.len();
            } else {
                offset = second_end + 1;
            }
        }
    }
    if let Some(source) = source {
        for expr in [
            "resultSet.getString( \"URL\" )",
            "resultSet.getString( \"URL_TX\" )",
            "outputRowBean.getUrl()",
            "daoOutputMenuItemBean.getUrl()",
        ] {
            let wrapped = format!(
                "({0} == null ? null : {0}.replace(\"{2}\", \"{1}\"))",
                expr, authority, source
            );
            // Match the original setter argument regardless of spaces around its parentheses.
            let canonical: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
            let mut offset = 0;
            while let Some(relative) = result[offset..].find("setUrl") {
                let start = offset + relative + "setUrl".len();
                let tail = &result[start..];
                let whitespace = tail.len() - tail.trim_start().len();
                let open = start + whitespace;
                if !result[open..].starts_with('(') {
                    offset = start;
                    continue;
                }
                let mut depth = 1;
                let mut close = None;
                for (index, ch) in result[open + 1..].char_indices() {
                    if ch == '(' {
                        depth += 1;
                    }
                    if ch == ')' {
                        depth -= 1;
                    }
                    if depth == 0 {
                        close = Some(open + 1 + index);
                        break;
                    }
                }
                let Some(close) = close else {
                    break;
                };
                let argument: String = result[open + 1..close]
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if argument == canonical {
                    result.replace_range(open + 1..close, &wrapped);
                    offset = open + 1 + wrapped.len();
                } else {
                    offset = close + 1;
                }
            }
        }
        for var in ["domainurl", "urltx"] {
            let map_var = if var == "domainurl" { "hmp" } else { "m" };
            let original = format!("String {}=(String){}.get(\"DOMAIN_URL_TX\");", var, map_var);
            if !result.lines().any(|line| {
                let line = line.trim();
                line.starts_with(&format!("{} =", var)) || line.starts_with(&format!("{}=", var))
            }) {
                result = result.replace(
                    &original,
                    &format!(
                        "{}\n\t\t\t\t\t{} = {} == null ? null : {}.replace(\"{}\", \"{}\");",
                        original, var, var, var, source, authority
                    ),
                );
            }
        }
    }
    for (marker, original) in protected {
        result = result.replace(&marker, &original);
    }
    result
}

/// Recompile every selected portal Java target on each Config action.
/// Use UTF-8 staging so mixed MS932/UTF-8 sources are never rewritten just to compile them.
fn compile_portal_targets(
    base: &Path,
    files: &[WebConfigFileStatus],
    tomcat_root: Option<&str>,
) -> Result<usize, String> {
    let pending: Vec<_> = inspect_portal_java_runtime(base, files)
        .into_iter()
        .collect();
    if pending.is_empty() {
        return Ok(0);
    }
    let source_root = base.join("src/main/java");
    let output_root = base.join("WebContent/WEB-INF/classes");
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let staging = std::env::temp_dir().join(format!(
        "web-helper-javac-{}-{}",
        std::process::id(),
        unique
    ));
    let sources = staging.join("src");
    let classes = staging.join("classes");
    let result = (|| -> Result<usize, String> {
        fs::create_dir_all(&sources).map_err(|e| e.to_string())?;
        fs::create_dir_all(&classes).map_err(|e| e.to_string())?;
        fn stage_java(from: &Path, to: &Path) -> Result<(), String> {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            for item in fs::read_dir(from).map_err(|e| e.to_string())? {
                let item = item.map_err(|e| e.to_string())?;
                let kind = item.file_type().map_err(|e| e.to_string())?;
                if kind.is_dir() {
                    stage_java(&item.path(), &to.join(item.file_name()))?;
                } else if kind.is_file()
                    && item.path().extension().and_then(|ext| ext.to_str()) == Some("java")
                {
                    let bytes = fs::read(item.path()).map_err(|e| e.to_string())?;
                    let (text, _) = detect_and_decode_text(&bytes);
                    fs::write(
                        to.join(item.file_name()),
                        text.trim_start_matches('\u{feff}').as_bytes(),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        }
        stage_java(&source_root, &sources)?;
        let mut classpath = vec![
            output_root.to_string_lossy().into_owned(),
            base.join("WebContent/WEB-INF/lib/*")
                .to_string_lossy()
                .into_owned(),
        ];
        if let Some(root) = tomcat_root {
            classpath.push(Path::new(root).join("lib/*").to_string_lossy().into_owned());
        }
        // Include additional existing library entries configured by Eclipse.
        if let Ok(bytes) = fs::read(base.join(".classpath")) {
            let (text, _) = detect_and_decode_text(&bytes);
            for tag in text.split('<').filter(|tag| tag.contains("kind=\"lib\"")) {
                if let Some(value) = tag
                    .split("path=\"")
                    .nth(1)
                    .and_then(|value| value.split('"').next())
                {
                    let path = PathBuf::from(value);
                    let path = if path.is_absolute() {
                        path
                    } else {
                        base.join(path)
                    };
                    if path.exists() {
                        classpath.push(path.to_string_lossy().into_owned());
                    }
                }
            }
        }
        let settings = load_settings();
        let home = settings
            .java_home
            .or_else(|| std::env::var("JAVA_HOME").ok());
        let javac = home
            .map(|home| PathBuf::from(home).join("bin/javac.exe"))
            .unwrap_or_else(|| PathBuf::from("javac"));
        let mut command = Command::new(javac);
        command
            .current_dir(base)
            .args([
                "-encoding",
                "UTF-8",
                "-proc:none",
                "-implicit:class",
                "-classpath",
            ])
            .arg(classpath.join(if cfg!(windows) { ";" } else { ":" }))
            .arg("-sourcepath")
            .arg(&sources)
            .arg("-d")
            .arg(&classes);
        for item in &pending {
            let relative = Path::new(&item.source_path)
                .strip_prefix(&source_root)
                .map_err(|e| e.to_string())?;
            command.arg(sources.join(relative));
        }
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let output = command.output().map_err(|e| {
            format!(
                "Cannot run javac. Select a JDK with a compiler in Java settings: {}",
                e
            )
        })?;
        if !output.status.success() {
            let (stderr, _) = detect_and_decode_text(&output.stderr);
            let (stdout, _) = detect_and_decode_text(&output.stdout);
            return Err(
                format!("javac failed ({}):\n{}\n{}", output.status, stderr, stdout)
                    .chars()
                    .take(16000)
                    .collect(),
            );
        }
        // Verify all requested outputs before publishing any compiled files.
        for item in &pending {
            let relative = Path::new(&item.source_path)
                .strip_prefix(&source_root)
                .map_err(|e| e.to_string())?;
            if !classes.join(relative).with_extension("class").is_file() {
                return Err(format!(
                    "javac did not produce the expected class for {}",
                    item.source_path
                ));
            }
        }
        fn publish(from: &Path, to: &Path) -> Result<usize, String> {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            let mut count = 0;
            for item in fs::read_dir(from).map_err(|e| e.to_string())? {
                let item = item.map_err(|e| e.to_string())?;
                if item.file_type().map_err(|e| e.to_string())?.is_dir() {
                    count += publish(&item.path(), &to.join(item.file_name()))?;
                } else if item.path().extension().and_then(|ext| ext.to_str()) == Some("class") {
                    fs::copy(item.path(), to.join(item.file_name())).map_err(|e| e.to_string())?;
                    count += 1;
                }
            }
            Ok(count)
        }
        publish(&classes, &output_root)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

fn inspect_properties_runtime(
    base: &Path,
    expected: &str,
    configured: Option<&str>,
    tomcat: Option<&str>,
) -> Vec<RuntimeConfigCheck> {
    let mut checks = Vec::new();
    let expected_path = Path::new(expected);
    let configured_path = configured.map(PathBuf::from);
    checks.push(RuntimeConfigCheck {
        key: "web_xml".into(),
        label: "Properties directory exists".into(),
        ok: configured_path
            .as_ref()
            .map(|p| p.is_dir())
            .unwrap_or(false),
        detail: configured.unwrap_or("property-dir is missing").to_string(),
    });
    // This job definition is required by shiire; other projects are checked when they supply it.
    let job = "stclibJob_p.properties";
    if base
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
        .contains("shiire")
        || expected_path.join(job).is_file()
    {
        let file = configured_path.as_ref().map(|p| p.join(job));
        checks.push(RuntimeConfigCheck {
            key: "web_xml".into(),
            label: format!("Required file: {}", job),
            ok: file.as_ref().map(|p| p.is_file()).unwrap_or(false),
            detail: file
                .map(|p| format_display_windows_path(&p))
                .unwrap_or_else(|| "property-dir is missing".into()),
        });
    }
    let deployed_location = detect_web_dir(base).join("WEB-INF/classes/propertie.location");
    if deployed_location.is_file() {
        let (needs_fix, _, detail) =
            check_propertie_location_needs_fix(&deployed_location, expected);
        checks.push(RuntimeConfigCheck {
            key: "web_xml".into(),
            label: "Deployed propertie.location".into(),
            ok: !needs_fix,
            detail: format!("{}: {}", deployed_location.display(), detail),
        });
    }
    if let Some(root) = tomcat {
        let info = crate::modules::tomcat_manager::inspect_tomcat_config(
            Some(root),
            Some(&base.to_string_lossy()),
        );
        for context in info
            .contexts
            .iter()
            .filter(|context| context.matches_project)
        {
            if let Some(doc_base) = &context.doc_base {
                let directory = PathBuf::from(doc_base);
                let directory = if directory.is_absolute() {
                    directory
                } else {
                    Path::new(root).join(&info.app_base).join(directory)
                };
                if directory.is_dir() {
                    let xml = directory.join("WEB-INF/web.xml");
                    let value = extract_web_xml_property_dir(&xml);
                    let ok = value
                        .as_deref()
                        .map(|value| {
                            normalize_slash_trim(value)
                                .eq_ignore_ascii_case(&normalize_slash_trim(expected))
                        })
                        .unwrap_or(false);
                    checks.push(RuntimeConfigCheck {
                        key: "web_xml".into(),
                        label: format!("Tomcat context {} property-dir", context.path),
                        ok,
                        detail: format!(
                            "{} -> {}",
                            xml.display(),
                            value.unwrap_or_else(|| "Missing property-dir".into())
                        ),
                    });
                }
            }
        }
    }
    checks
}

fn inspect_portal_java_runtime(
    base: &Path,
    files: &[WebConfigFileStatus],
) -> Vec<PortalJavaRuntimeCheck> {
    let source_root = base.join("src/main/java");
    let output_root = base.join("WebContent/WEB-INF/classes");
    files.iter().filter_map(|file| {
        let source = Path::new(file.path.as_deref()?);
        if !source.extension()?.to_str()?.eq_ignore_ascii_case("java") { return None; }
        let relative = source.strip_prefix(&source_root).ok()?;
        let class = output_root.join(relative).with_extension("class");
        let source_time = fs::metadata(source).and_then(|m| m.modified()).ok();
        let class_time = fs::metadata(&class).and_then(|m| m.modified()).ok();
        let ok = match (source_time, class_time) { (Some(source), Some(compiled)) => compiled >= source, _ => false };
        let detail = if !class.is_file() { "Compiled class is missing from the deployed WEB-INF/classes. Build is required; Auto Config only edits source." }
            else if !ok { "Compiled class is older than source or its timestamp cannot be checked. Rebuild and redeploy before testing." }
            else { "Compiled class exists and is not older than source. Application startup still needs runtime verification." };
        Some(PortalJavaRuntimeCheck { source_path: file.path.clone()?, class_path: format_display_windows_path(&class), ok, detail: detail.to_string() })
    }).collect()
}

fn collect_java_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_java_files(&path, out);
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("java"))
                .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn find_matching_java_file<'a>(
    all_java_files: &'a [PathBuf],
    source_root: &Path,
    seen: &std::collections::HashSet<String>,
    rel: &str,
    file_name: &str,
) -> Option<&'a PathBuf> {
    let rel_lower = rel.to_lowercase();
    let exact_rel_match = all_java_files.iter().find(|path| {
        let key = normalize_path_key(path);
        !seen.contains(&key)
            && path
                .strip_prefix(source_root)
                .ok()
                .map(|p| normalize_path_key(p) == rel_lower)
                .unwrap_or(false)
    });

    exact_rel_match.or_else(|| {
        all_java_files.iter().find(|path| {
            let key = normalize_path_key(path);
            !seen.contains(&key)
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.eq_ignore_ascii_case(file_name))
                    .unwrap_or(false)
        })
    })
}

fn resolve_portal_java_paths(base: &Path) -> Vec<PathBuf> {
    let source_root = base.join("src/main/java");
    let mut all_java_files = Vec::new();
    if source_root.is_dir() {
        collect_java_files(&source_root, &mut all_java_files);
        all_java_files.sort_by_key(|p| normalize_path_key(p));
    }

    let canonical_rels = [
        "jp/co/vinculumjapan/mdware/portal/dao/web/impl/FunctionGroupDao.java",
        "jp/co/vinculumjapan/mdware/portal/struts/action/BizmenuAction.java",
        "jp/co/vinculumjapan/mdware/portal/struts/action/PortalmainAction.java",
        "jp/co/vinculumjapan/mdware/sso/server/dao/web/impl/CreateUserAllUrlDao.java",
    ];

    let mut seen = std::collections::HashSet::new();
    let mut resolved = Vec::new();

    for rel in canonical_rels {
        let canonical_name = Path::new(rel)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();

        if let Some(matched) =
            find_matching_java_file(&all_java_files, &source_root, &seen, rel, canonical_name)
        {
            seen.insert(normalize_path_key(matched));
            resolved.push(matched.clone());
        } else {
            resolved.push(source_root.join(rel));
        }
    }

    let optional_targets = [
        (
            "jp/co/vinculumjapan/mdware/portal/dao/web/impl/PortalMainDao.java",
            "PortalMainDao.java",
        ),
        (
            "jp/co/vinculumjapan/mdware/portal/dao/web/impl/PortalMainDaoImpl.java",
            "PortalMainDaoImpl.java",
        ),
    ];

    for (rel, file_name) in optional_targets {
        if let Some(matched) =
            find_matching_java_file(&all_java_files, &source_root, &seen, rel, file_name)
        {
            seen.insert(normalize_path_key(matched));
            resolved.push(matched.clone());
        }
    }

    resolved
}

fn inspect_portal_files(base: &Path, domain: &str) -> Vec<WebConfigFileStatus> {
    if !base
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
        .contains("portal")
    {
        return Vec::new();
    }
    let mut paths = vec![
        base.join(".project"),
        find_properties_dir_file(base, "ssoserver.properties")
            .unwrap_or_else(|| base.join("WebContent/WEB-INF/properties/ssoserver.properties")),
    ];
    paths.extend(resolve_portal_java_paths(base));
    paths
        .into_iter()
        .map(|path| {
            let display = format_display_windows_path(&path);
            let found = path.is_file();
            let needs_fix = fs::read(&path)
                .map(|bytes| {
                    let (text, _) = detect_and_decode_text(&bytes);
                    configure_portal_text_with_source(
                        &path,
                        &text,
                        domain,
                        if text.contains(".replace(") || text.contains(".replaceAll(") {
                            None
                        } else {
                            Some("source-required")
                        },
                    ) != text
                })
                .unwrap_or(false);
            WebConfigFileStatus {
                found,
                path: found.then(|| display.clone()),
                expected_path: display,
                needs_fix,
                status: if !found {
                    "MISSING"
                } else if needs_fix {
                    "NEEDS FIX"
                } else {
                    "OK"
                }
                .to_string(),
                detail: "Portal configuration".to_string(),
            }
        })
        .collect()
}

#[cfg(test)]
mod portal_config_tests {
    use super::*;
    #[test]
    fn user_source_and_tomcat_target_are_independent() {
        let path = Path::new("PortalmainAction.java");
        let original = "formRowBean.setUrl( outputRowBean.getUrl());";
        let first = configure_portal_text_with_source(
            path,
            original,
            "http://172.16.0.150:8080",
            Some("192.168.1.20:8090"),
        );
        assert!(first.contains(".replace(\"192.168.1.20:8090\", \"172.16.0.150:8080\")"));
        let second = configure_portal_text_with_source(
            path,
            &first,
            "http://localhost:8085",
            Some("10.1.2.3:9000"),
        );
        assert!(second.contains(".replace(\"10.1.2.3:9000\", \"localhost:8085\")"));
        assert!(!second.contains("192.168.1.20"));
        assert_eq!(
            configure_portal_text_with_source(
                path,
                &second,
                "http://localhost:8085",
                Some("10.1.2.3:9000")
            ),
            second
        );
        let retarget = configure_portal_text(path, &second, "http://localhost:9090");
        assert!(retarget.contains(".replace(\"10.1.2.3:9000\", \"localhost:9090\")"));
        assert_eq!(
            configure_portal_text(path, original, "http://localhost:9090"),
            original
        );
    }

    #[test]
    fn portal_main_replaces_menu_url_with_configured_authority() {
        let path = Path::new("PortalmainAction.java");
        let updated = configure_portal_text_with_source(
            path,
            "formRowBean.setUrl( outputRowBean.getUrl());",
            "http://172.16.0.150:8080",
            Some("10.60.143.113:8080"),
        );
        assert_eq!(updated, "formRowBean.setUrl((outputRowBean.getUrl() == null ? null : outputRowBean.getUrl().replace(\"10.60.143.113:8080\", \"172.16.0.150:8080\")));");
        assert_eq!(
            configure_portal_text(path, &updated, "http://172.16.0.150:8080"),
            updated
        );
    }

    #[test]
    fn portal_setter_spacing_and_non_menu_urls() {
        let source = "formRowBean.setUrl( outputRowBean.getUrl());\nformRowBean.setUrl(outputRowBean.getUrl() );\ndummyAuthBean.setUrl( ru.getPropertie(iEntries.next().toString()) );";
        let updated = configure_portal_text_with_source(
            Path::new("PortalmainAction.java"),
            source,
            "http://172.16.0.196:8085",
            Some("10.60.143.113:8080"),
        );
        assert_eq!(updated.matches(".replace(").count(), 2);
        assert!(updated
            .contains("dummyAuthBean.setUrl( ru.getPropertie(iEntries.next().toString()) );"));
        assert_eq!(
            configure_portal_text(
                Path::new("PortalmainAction.java"),
                &updated,
                "http://172.16.0.196:8085"
            ),
            updated
        );
        let dummy = "in.setUrl(\"http://128.62.10.62:8090/systemA/16_A.html\");";
        assert_eq!(
            configure_portal_text(
                Path::new("CreateUserAllUrlDao.java"),
                dummy,
                "http://172.16.0.196:8085"
            ),
            dummy
        );
    }

    #[test]
    fn portal_urls_are_null_safe_idempotent_and_retargetable() {
        let path = Path::new("FunctionGroupDao.java");
        let original = "rowBean.setUrl( resultSet.getString( \"URL\" ) );";
        let first = configure_portal_text_with_source(
            path,
            original,
            "http://localhost:8085",
            Some("10.60.143.113:8080"),
        );
        assert!(first.contains("== null ? null"));
        assert!(first.contains(".replace(\"10.60.143.113:8080\", \"localhost:8085\")"));
        assert_eq!(
            configure_portal_text(path, &first, "http://localhost:8085"),
            first
        );
        let second = configure_portal_text(path, &first, "http://localhost:9090");
        assert!(!second.contains("localhost:8085"));
        assert!(second.contains("localhost:9090"));
        let server = "# comment\r\nSsoServerUrl=http://old\r\nPdaSsoServerUrl=http://keep\r\n";
        assert_eq!(
            configure_portal_text(
                Path::new("ssoserver.properties"),
                server,
                "http://localhost:9090"
            ),
            "# comment\r\nSsoServerUrl=http://localhost:9090\r\nPdaSsoServerUrl=http://keep\r\n"
        );
    }

    #[test]
    fn inspect_portal_files_preserves_actual_case_and_excludes_unrelated_actions() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("test_portal_case_filter_{}", unique));
        let action_dir = base.join("src/main/java/jp/co/vinculumjapan/mdware/portal/struts/action");
        let dao_dir = base.join("src/main/java/jp/co/vinculumjapan/mdware/portal/dao/web/impl");
        fs::create_dir_all(&action_dir).unwrap();
        fs::create_dir_all(&dao_dir).unwrap();

        let main_action = action_dir.join("PortalMainAction.java");
        let main_dao = dao_dir.join("PortalMainDao.java");
        let excluded_names = [
            "EobizmenuAction.java",
            "EobmainAction.java",
            "GenkinmainAction.java",
            "TablestmainAction.java",
        ];

        fs::write(
            &main_action,
            "formRowBean.setUrl( outputRowBean.getUrl());\n",
        )
        .unwrap();
        fs::write(
            &main_dao,
            "rowMenuItemBean.setUrl( resultSet.getString( \"URL_TX\" ) );\n",
        )
        .unwrap();
        for excluded in excluded_names {
            fs::write(
                action_dir.join(excluded),
                "formRowBean.setUrl( outputRowBean.getUrl());\n",
            )
            .unwrap();
        }

        let files = inspect_portal_files(&base, "http://localhost:8080");
        let main_status = files
            .iter()
            .find(|f| {
                f.expected_path
                    .to_lowercase()
                    .ends_with("portalmainaction.java")
            })
            .expect("PortalMainAction.java entry should exist");
        assert!(main_status.found);
        assert!(main_status
            .path
            .as_deref()
            .unwrap_or("")
            .ends_with("PortalMainAction.java"));
        assert!(main_status.needs_fix);

        let dao_status = files
            .iter()
            .find(|f| f.expected_path.ends_with("PortalMainDao.java"))
            .expect("PortalMainDao.java entry should exist");
        assert!(dao_status.found);
        assert!(dao_status.needs_fix);

        for excluded in excluded_names {
            let lower = excluded.to_lowercase();
            assert!(
                !files
                    .iter()
                    .any(|f| f.expected_path.to_lowercase().ends_with(&lower)),
                "Excluded action {} should not be listed",
                excluded
            );
        }

        for target in [&main_action, &main_dao] {
            let content = fs::read_to_string(target).unwrap();
            let updated = configure_portal_text_with_source(
                target,
                &content,
                "http://localhost:8080",
                Some("10.60.143.113:8080"),
            );
            fs::write(target, updated).unwrap();
        }

        let after = inspect_portal_files(&base, "http://localhost:8080");
        let main_after = after
            .iter()
            .find(|f| f.expected_path.ends_with("PortalMainAction.java"))
            .unwrap();
        let dao_after = after
            .iter()
            .find(|f| f.expected_path.ends_with("PortalMainDao.java"))
            .unwrap();
        assert!(!main_after.needs_fix);
        assert!(!dao_after.needs_fix);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn portal_main_dao_replaces_url_tx_and_is_detected() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("test_portal_main_dao_{}", unique));
        let dao_dir = base.join("src/main/java/jp/co/vinculumjapan/mdware/portal/dao/web/impl");
        fs::create_dir_all(&dao_dir).unwrap();

        let dao_file = dao_dir.join("PortalMainDao.java");
        let original = "/* URL setting */\n\t\t\trowMenuItemBean.setUrl( resultSet.getString( \"URL_TX\" ) );\n";
        fs::write(&dao_file, original).unwrap();

        let files = inspect_portal_files(&base, "http://172.16.0.196:8085");
        let dao_status = files
            .iter()
            .find(|f| f.expected_path.ends_with("PortalMainDao.java"))
            .expect("PortalMainDao.java should be detected");
        assert!(dao_status.found);
        assert!(dao_status.needs_fix);

        let updated = configure_portal_text_with_source(
            &dao_file,
            original,
            "http://172.16.0.196:8085",
            Some("10.60.143.113:8080"),
        );
        assert!(updated.contains(
            "rowMenuItemBean.setUrl((resultSet.getString( \"URL_TX\" ) == null ? null : resultSet.getString( \"URL_TX\" ).replace(\"10.60.143.113:8080\", \"172.16.0.196:8085\")));"
        ));

        fs::write(&dao_file, &updated).unwrap();
        let after = inspect_portal_files(&base, "http://172.16.0.196:8085");
        let dao_after = after
            .iter()
            .find(|f| f.expected_path.ends_with("PortalMainDao.java"))
            .expect("PortalMainDao.java should still be listed after config");
        assert!(!dao_after.needs_fix);

        let retarget = configure_portal_text(&dao_file, &updated, "http://localhost:9090");
        assert!(retarget.contains(".replace(\"10.60.143.113:8080\", \"localhost:9090\")"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn function_group_dao_rewrites_url_even_when_sql_mentions_domain_url_tx() {
        let path = Path::new("FunctionGroupDao.java");
        let original = "String sql = \"SELECT DOMAIN_URL_TX AS URL FROM R_PORTAL_SUBSYSTEM\";\n\t\t\t/* set URL */\n\t\t\trowBean.setUrl( resultSet.getString( \"URL\" ) );\n";
        let updated = configure_portal_text_with_source(
            path,
            original,
            "http://172.16.0.196:8085",
            Some("10.60.143.113:8080"),
        );
        assert!(updated.contains("SELECT DOMAIN_URL_TX AS URL"));
        assert!(updated.contains(
            "rowBean.setUrl((resultSet.getString( \"URL\" ) == null ? null : resultSet.getString( \"URL\" ).replace(\"10.60.143.113:8080\", \"172.16.0.196:8085\")));"
        ));
    }

    #[test]
    fn create_user_all_url_dao_uses_user_source_not_map_var() {
        let path = Path::new("CreateUserAllUrlDao.java");
        let original = concat!(
            "\t\t\t\t\tString domainurl=(String)hmp.get(\"DOMAIN_URL_TX\");\n",
            "\t\t\t\t\tString urltx=(String)m.get(\"DOMAIN_URL_TX\");\n"
        );
        let updated = configure_portal_text_with_source(
            path,
            original,
            "http://172.16.0.196:8085",
            Some("10.60.143.113:8080"),
        );
        assert!(updated.contains(
            "domainurl = domainurl == null ? null : domainurl.replace(\"10.60.143.113:8080\", \"172.16.0.196:8085\");"
        ));
        assert!(updated.contains(
            "urltx = urltx == null ? null : urltx.replace(\"10.60.143.113:8080\", \"172.16.0.196:8085\");"
        ));
        assert!(!updated.contains(".replace(\"hmp\","));
        assert!(!updated.contains(".replace(\"m\","));

        let broken_before = concat!(
            "\t\t\t\t\tString domainurl=(String)hmp.get(\"DOMAIN_URL_TX\");\n",
            "\t\t\t\t\tdomainurl = domainurl == null ? null : domainurl.replace(\"hmp\", \"172.16.0.196:8085\");\n"
        );
        let repaired = configure_portal_text_with_source(
            path,
            broken_before,
            "http://172.16.0.196:8085",
            Some("10.60.143.113:8080"),
        );
        assert!(repaired.contains(".replace(\"10.60.143.113:8080\", \"172.16.0.196:8085\")"));
        assert!(!repaired.contains(".replace(\"hmp\","));
    }

    #[test]
    fn web_xml_ignores_comments_and_adds_ms932_character_encoding() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("test_webxml_ms932_{}", unique));
        let web_inf = base.join("WebContent/WEB-INF");
        let props_dir = web_inf.join("properties");
        fs::create_dir_all(&props_dir).unwrap();
        let web_xml = web_inf.join("web.xml");
        let original = concat!(
            "<web-app>\n",
            "  <context-param>\n",
            "    <param-name>property-dir</param-name>\n",
            "    <!-- <param-value>C:/eclipse3.1/workspace/mdware/WebContent/WEB-INF/properties</param-value> -->\n",
            "    <param-value>C:/old/properties</param-value>\n",
            "  </context-param>\n",
            "</web-app>\n"
        );
        fs::write(props_dir.join("database.properties"), "user=test\n").unwrap();
        fs::write(&web_xml, original).unwrap();

        let extracted = extract_web_xml_property_dir(&web_xml);
        assert_eq!(extracted.as_deref(), Some("C:/old/properties"));

        let before = inspect_web_project(&base.to_string_lossy());
        assert!(before.web_xml.needs_fix);
        let expected_props = before.expected_properties_dir;
        let changed = update_web_xml_property_dir(&web_xml, &expected_props).unwrap();
        assert!(changed);

        let updated = fs::read_to_string(&web_xml).unwrap();
        assert!(updated.contains("<!-- <param-value>C:/eclipse3.1/workspace/mdware/WebContent/WEB-INF/properties</param-value> -->"));
        assert!(updated.contains(&format!("<param-value>{}</param-value>", expected_props)));
        assert!(updated.contains("<request-character-encoding>MS932</request-character-encoding>"));
        assert!(updated.contains("<response-character-encoding>MS932</response-character-encoding>"));

        let inspected = inspect_web_project(&base.to_string_lossy());
        assert!(!inspected.web_xml.needs_fix, "detail: {}", inspected.web_xml.detail);
        assert_eq!(inspected.web_xml.status, "OK");

        let _ = fs::remove_dir_all(&base);
    }
}
