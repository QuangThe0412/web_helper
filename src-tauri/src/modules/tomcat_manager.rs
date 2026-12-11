use crate::modules::db_manager::{parse_properties_lowercased, split_property_key_value};
use crate::modules::encoding::{
    detect_and_decode_text, detect_xml_declared_encoding, encode_text, escape_properties_value,
    TextEncoding,
};
use crate::modules::settings::{canonicalize_project_display_path, format_display_windows_path};
use crate::modules::web_config::{
    derive_eclipse_tomcat_runtime_name, detect_java_env, detect_local_tomcat,
    find_sso_client_properties_file,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::Emitter;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatUserEntry {
    pub username: String,
    pub password: String,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatConnectorInfo {
    pub protocol: String,
    pub port: String,
    pub redirect_port: Option<String>,
    pub scheme: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatContextEntry {
    pub path: String,
    pub doc_base: Option<String>,
    pub source: String,
    pub matches_project: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatInspection {
    pub path_selected: bool,
    pub valid_tomcat_dir: bool,
    pub tomcat_path: Option<String>,
    pub runtime_name: String,
    pub server_xml_path: Option<String>,
    pub tomcat_users_path: Option<String>,
    pub host_name: String,
    pub app_base: String,
    pub http_protocol: Option<String>,
    pub http_port: Option<String>,
    pub https_redirect_port: Option<String>,
    pub connectors: Vec<TomcatConnectorInfo>,
    pub configured_url: Option<String>,
    pub manager_url: Option<String>,
    pub host_manager_url: Option<String>,
    pub roles: Vec<String>,
    pub users: Vec<TomcatUserEntry>,
    pub has_commented_users_or_roles: bool,
    pub commented_roles_count: usize,
    pub commented_users_count: usize,
    pub contexts: Vec<TomcatContextEntry>,
    pub project_loaded_in_context: bool,
    pub matched_context_path: Option<String>,
    pub matched_context_source: Option<String>,
    pub matched_context_doc_base: Option<String>,
    pub project_context_url: Option<String>,
    pub sso_properties_found: bool,
    pub sso_portal_domain: Option<String>,
    pub sso_portal_context_path: Option<String>,
    pub sso_full_url: Option<String>,
    pub sso_mapping_status: String,
    pub sso_mapping_ok: bool,
    pub sso_mapping_detail: String,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicIpResult {
    pub ip: String,
    pub target_url: String,
    pub updated_files: Vec<String>,
    pub changes: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInterfaceIp {
    pub ip: String,
    pub interface_name: String,
    pub is_primary: bool,
    pub is_virtual: bool,
    #[serde(default)]
    pub port_reachable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortForwardRule {
    pub listen_address: String,
    pub listen_port: String,
    pub connect_address: String,
    pub connect_port: String,
    #[serde(default)]
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortNetworkStatus {
    pub port: u16,
    pub is_listening: bool,
    pub bind_addresses: Vec<String>,
    pub bound_external: bool,
    pub listening_detail: String,
    pub firewall_rule_open: bool,
    #[serde(default)]
    pub managed_firewall_rule_open: bool,
    pub firewall_detail: String,
    #[serde(default)]
    pub open_external_ips: Vec<String>,
    pub port_forwards: Vec<PortForwardRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicIpPreview {
    pub detected_ip: String,
    pub available_ips: Vec<String>,
    pub interfaces: Vec<NetworkInterfaceIp>,
    pub port_status: PortNetworkStatus,
    pub tomcat_found: bool,
    pub tomcat_server_xml: Option<String>,
    pub tomcat_old_host: String,
    pub tomcat_old_url: String,
    pub tomcat_new_url: String,
    pub http_scheme: String,
    pub http_port: String,
    pub sso_found: bool,
    pub sso_file: Option<String>,
    pub sso_old_domain: Option<String>,
    pub sso_old_ip: Option<String>,
    pub sso_new_domain: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatCmdStatus {
    pub state: String,
    pub running: bool,
    pub pid: Option<u32>,
    pub tomcat_path: Option<String>,
    pub url: Option<String>,
    pub message: String,
    pub logs: Vec<String>,
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn extract_xml_comment_blocks(xml: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            blocks.push(after[..end].to_string());
            rest = &after[end + 3..];
        } else {
            blocks.push(after.to_string());
            break;
        }
    }
    blocks
}

fn extract_xml_tags(xml: &str, tag_name: &str) -> Vec<String> {
    let lower = xml.to_lowercase();
    let needle = format!("<{}", tag_name.to_lowercase());
    let mut results = Vec::new();
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find(&needle) {
        let start = cursor + rel;
        let after_name = start + needle.len();
        if let Some(next_byte) = xml.as_bytes().get(after_name) {
            if !next_byte.is_ascii_whitespace() && *next_byte != b'/' && *next_byte != b'>' {
                cursor = after_name;
                continue;
            }
        }
        let Some(end_rel) = xml[after_name..].find('>') else {
            break;
        };
        let tag_end = after_name + end_rel + 1;
        results.push(xml[start..tag_end].to_string());
        cursor = tag_end;
    }

    results
}

fn unescape_xml_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn extract_xml_attr(tag_str: &str, attr_name: &str) -> Option<String> {
    let lower = tag_str.to_lowercase();
    let target = attr_name.to_lowercase();
    let mut search_from = 0usize;

    while let Some(rel) = lower[search_from..].find(&target) {
        let idx = search_from + rel;
        let prev_ok = idx > 0
            && lower
                .as_bytes()
                .get(idx - 1)
                .map(|b| b.is_ascii_whitespace())
                .unwrap_or(false);
        let after = idx + target.len();
        if prev_ok {
            let rest = &tag_str[after..];
            let trimmed_eq = rest.trim_start();
            if let Some(after_eq) = trimmed_eq.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                if let Some(q) = val_start.chars().next().filter(|c| *c == '"' || *c == '\'') {
                    let inner = &val_start[1..];
                    if let Some(end_q) = inner.find(q) {
                        return Some(unescape_xml_entities(inner[..end_q].trim()));
                    }
                }
            }
        }
        search_from = after;
    }
    None
}

fn replace_xml_attr_in_tag(tag_str: &str, attr_name: &str, new_val: &str) -> (String, bool) {
    let lower = tag_str.to_lowercase();
    let target = attr_name.to_lowercase();
    let mut search_from = 0usize;

    while let Some(rel) = lower[search_from..].find(&target) {
        let idx = search_from + rel;
        let prev_ok = idx > 0
            && lower
                .as_bytes()
                .get(idx - 1)
                .map(|b| b.is_ascii_whitespace())
                .unwrap_or(false);
        let after = idx + target.len();
        if prev_ok {
            let rest = &tag_str[after..];
            let eq_offset = rest.len() - rest.trim_start().len();
            if let Some(after_eq) = rest[eq_offset..].strip_prefix('=') {
                let q_offset = after_eq.len() - after_eq.trim_start().len();
                let val_start = &after_eq[q_offset..];
                if let Some(q) = val_start.chars().next().filter(|c| *c == '"' || *c == '\'') {
                    let inner = &val_start[1..];
                    if let Some(end_q) = inner.find(q) {
                        let abs_val_start = after + eq_offset + 1 + q_offset + 1;
                        let abs_val_end = abs_val_start + end_q;
                        let old_val = &tag_str[abs_val_start..abs_val_end];
                        if old_val == new_val {
                            return (tag_str.to_string(), false);
                        }
                        let mut out = String::with_capacity(tag_str.len() + new_val.len());
                        out.push_str(&tag_str[..abs_val_start]);
                        out.push_str(new_val);
                        out.push_str(&tag_str[abs_val_end..]);
                        return (out, true);
                    }
                }
            }
        }
        search_from = after;
    }
    (tag_str.to_string(), false)
}

pub fn extract_host_or_ip(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find("://") {
        s = &s[idx + 3..];
    }
    if let Some(slash) = s.find('/') {
        s = &s[..slash];
    }
    if let Some(at) = s.rfind('@') {
        s = &s[at + 1..];
    }
    let host = if let Some(rest) = s.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else if let Some(colon) = s.rfind(':') {
        &s[..colon]
    } else {
        s
    };
    let clean = host.trim().to_lowercase();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn hosts_or_ips_match(a: &str, b: &str) -> bool {
    let al = a.trim().to_lowercase();
    let bl = b.trim().to_lowercase();
    if al == bl {
        return true;
    }
    let is_loopback = |v: &str| v == "localhost" || v == "127.0.0.1" || v == "::1";
    is_loopback(&al) && is_loopback(&bl)
}

fn normalize_context_path(raw: &str) -> String {
    let t = raw.trim().replace('\\', "/");
    if t.is_empty() || t == "/" {
        return "/".to_string();
    }
    let with_lead = if t.starts_with('/') {
        t
    } else {
        format!("/{}", t)
    };
    with_lead.trim_end_matches('/').to_string()
}

fn normalize_fs_compare(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').replace('/', "\\");
    let stripped = if trimmed.len() > 3 {
        trimmed.trim_end_matches('\\')
    } else {
        trimmed.as_str()
    };
    if let Ok(canon) = fs::canonicalize(Path::new(stripped)) {
        format_display_windows_path(&canon)
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    } else {
        stripped
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    }
}

fn format_connector_url(scheme: &str, host: &str, port: &str) -> String {
    let clean_scheme = if scheme.eq_ignore_ascii_case("https") {
        "https"
    } else {
        "http"
    };
    let clean_port = port.trim();
    if (clean_scheme == "http" && clean_port == "80")
        || (clean_scheme == "https" && clean_port == "443")
        || clean_port.is_empty()
    {
        format!("{}://{}", clean_scheme, host)
    } else {
        format!("{}://{}:{}", clean_scheme, host, clean_port)
    }
}

fn context_path_from_xml_stem(stem: &str) -> String {
    if stem.eq_ignore_ascii_case("ROOT") {
        "/".to_string()
    } else {
        format!("/{}", stem.replace('#', "/"))
    }
}

fn resolve_doc_base_path(doc_base: &str, tomcat_dir: &Path, app_base: &str) -> String {
    let p = Path::new(doc_base.trim());
    if p.is_absolute() {
        normalize_fs_compare(doc_base)
    } else {
        let base_dir = if Path::new(app_base).is_absolute() {
            PathBuf::from(app_base)
        } else {
            tomcat_dir.join(app_base)
        };
        let joined = base_dir.join(p);
        normalize_fs_compare(&joined.to_string_lossy())
    }
}

fn does_context_match_project(
    ctx_path: &str,
    doc_base: Option<&str>,
    tomcat_dir: &Path,
    app_base: &str,
    proj_norm: Option<&str>,
    proj_name_lower: Option<&str>,
    sso_ctx_norm: Option<&str>,
) -> (bool, bool) {
    if let (Some(db), Some(pn)) = (doc_base, proj_norm) {
        let resolved_db = resolve_doc_base_path(db, tomcat_dir, app_base);
        if !resolved_db.is_empty()
            && (resolved_db == pn
                || resolved_db == format!("{}/webcontent", pn)
                || resolved_db == format!("{}/src/main/webapp", pn)
                || resolved_db.starts_with(&format!("{}/", pn)))
        {
            return (true, true);
        }
    }

    let norm_ctx = normalize_context_path(ctx_path).to_lowercase();
    if let Some(sso_c) = sso_ctx_norm {
        if !sso_c.is_empty() && norm_ctx == sso_c.to_lowercase() {
            return (true, false);
        }
    }
    if let Some(p_name) = proj_name_lower {
        if !p_name.is_empty() && norm_ctx == format!("/{}", p_name) {
            return (true, false);
        }
    }
    (false, false)
}

fn is_unnecessary_builtin_tomcat_context(
    ctx_path: &str,
    doc_base: Option<&str>,
    tomcat_dir: &Path,
    app_base: &str,
    matches_project: bool,
) -> bool {
    if matches_project {
        return false;
    }
    let norm_ctx = normalize_context_path(ctx_path).to_lowercase();
    if matches!(
        norm_ctx.as_str(),
        "/docs" | "/examples" | "/manager" | "/host-manager"
    ) {
        return true;
    }
    if norm_ctx == "/" {
        match doc_base {
            None => return true,
            Some(db) => {
                let resolved = resolve_doc_base_path(db, tomcat_dir, app_base);
                let tc_app_base = if Path::new(app_base).is_absolute() {
                    normalize_fs_compare(app_base)
                } else {
                    normalize_fs_compare(&tomcat_dir.join(app_base).to_string_lossy())
                };
                if resolved == format!("{}/root", tc_app_base) {
                    return true;
                }
            }
        }
    }
    false
}

fn empty_tomcat_inspection(
    path_selected: bool,
    tomcat_path: Option<String>,
    error_message: Option<String>,
) -> TomcatInspection {
    let runtime_name = derive_eclipse_tomcat_runtime_name(tomcat_path.as_deref());
    TomcatInspection {
        path_selected,
        valid_tomcat_dir: false,
        tomcat_path,
        runtime_name,
        server_xml_path: None,
        tomcat_users_path: None,
        host_name: "localhost".to_string(),
        app_base: "webapps".to_string(),
        http_protocol: None,
        http_port: None,
        https_redirect_port: None,
        connectors: Vec::new(),
        configured_url: None,
        manager_url: None,
        host_manager_url: None,
        roles: Vec::new(),
        users: Vec::new(),
        has_commented_users_or_roles: false,
        commented_roles_count: 0,
        commented_users_count: 0,
        contexts: Vec::new(),
        project_loaded_in_context: false,
        matched_context_path: None,
        matched_context_source: None,
        matched_context_doc_base: None,
        project_context_url: None,
        sso_properties_found: false,
        sso_portal_domain: None,
        sso_portal_context_path: None,
        sso_full_url: None,
        sso_mapping_status: "NOT_CONFIGURED".to_string(),
        sso_mapping_ok: false,
        sso_mapping_detail: "Select a valid Apache Tomcat directory first.".to_string(),
        error_message,
    }
}

/// Inspect Apache Tomcat configuration (`server.xml`, `tomcat-users.xml`, contexts)
/// and validate SSO Client IP/Host mapping for the current project.
pub fn inspect_tomcat_config(
    tomcat_path: Option<&str>,
    project_path: Option<&str>,
) -> TomcatInspection {
    let clean_proj = project_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(canonicalize_project_display_path)
        .filter(|s| !s.is_empty());

    let resolved_tc = tomcat_path
        .map(|s| s.trim().trim_matches('"').replace('\\', "/"))
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| detect_local_tomcat(clean_proj.as_deref().unwrap_or("")));

    let Some(tc_str) = resolved_tc else {
        return empty_tomcat_inspection(
            false,
            None,
            Some("No Apache Tomcat folder has been selected yet.".to_string()),
        );
    };

    let tc_dir = PathBuf::from(tc_str.replace('/', "\\"));
    let valid_dir = tc_dir.is_dir()
        && (tc_dir.join("conf").is_dir()
            || tc_dir.join("bin").is_dir()
            || tc_dir.join("lib").is_dir());
    let tc_display = format_display_windows_path(&tc_dir).replace('\\', "/");

    if !valid_dir {
        return empty_tomcat_inspection(
            true,
            Some(tc_display.clone()),
            Some(format!(
                "Selected folder is not a valid Apache Tomcat directory (missing conf/bin/lib): {}",
                tc_display
            )),
        );
    }

    let runtime_name = derive_eclipse_tomcat_runtime_name(Some(&tc_display));
    let mut host_name = "localhost".to_string();
    let mut engine_name = "Catalina".to_string();
    let mut context_xml_base: Option<PathBuf> = None;
    let mut app_base = "webapps".to_string();
    let mut connectors: Vec<TomcatConnectorInfo> = Vec::new();
    let mut server_xml_contexts: Vec<(String, Option<String>, String)> = Vec::new();
    let mut raw_contexts: Vec<(String, Option<String>, String)> = Vec::new();

    // 1. Parse conf/server.xml
    let server_xml_pb = tc_dir.join("conf").join("server.xml");
    let server_xml_path = if server_xml_pb.is_file() {
        if let Ok(bytes) = fs::read(&server_xml_pb) {
            let (raw, _) = detect_and_decode_text(&bytes);
            let clean = strip_xml_comments(&raw);

            if let Some(engine_tag) = extract_xml_tags(&clean, "Engine").into_iter().next() {
                engine_name = extract_xml_attr(&engine_tag, "name").unwrap_or_else(|| "Catalina".to_string());
            }
            if let Some(host_tag) = extract_xml_tags(&clean, "Host").into_iter().next() {
                context_xml_base = extract_xml_attr(&host_tag, "xmlBase").filter(|v| !v.trim().is_empty()).map(|v| { let path = PathBuf::from(v); if path.is_absolute() { path } else { tc_dir.join(path) } });
                if let Some(name) = extract_xml_attr(&host_tag, "name").filter(|s| !s.is_empty()) {
                    host_name = name;
                }
                if let Some(ab) = extract_xml_attr(&host_tag, "appBase").filter(|s| !s.is_empty()) {
                    app_base = ab;
                }
            }

            for conn_tag in extract_xml_tags(&clean, "Connector") {
                let port = match extract_xml_attr(&conn_tag, "port") {
                    Some(p) if !p.is_empty() => p,
                    _ => continue,
                };
                let protocol = extract_xml_attr(&conn_tag, "protocol")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "HTTP/1.1".to_string());
                let redirect_port =
                    extract_xml_attr(&conn_tag, "redirectPort").filter(|s| !s.is_empty());
                let ssl_enabled = extract_xml_attr(&conn_tag, "SSLEnabled")
                    .map(|v| v.eq_ignore_ascii_case("true"))
                    .unwrap_or(false);
                let scheme = extract_xml_attr(&conn_tag, "scheme")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        if ssl_enabled {
                            "https".to_string()
                        } else {
                            "http".to_string()
                        }
                    });
                let url = if protocol.to_lowercase().contains("ajp") {
                    format!("ajp://{}:{}", host_name, port)
                } else {
                    format_connector_url(&scheme, &host_name, &port)
                };
                connectors.push(TomcatConnectorInfo {
                    protocol,
                    port,
                    redirect_port,
                    scheme,
                    url,
                });
            }

            for ctx_tag in extract_xml_tags(&clean, "Context") {
                let path = extract_xml_attr(&ctx_tag, "path")
                    .map(|p| normalize_context_path(&p))
                    .unwrap_or_else(|| "/".to_string());
                let doc_base =
                    extract_xml_attr(&ctx_tag, "docBase").filter(|s| !s.trim().is_empty());
                server_xml_contexts.push((path, doc_base, "conf/server.xml".to_string()));
            }
        }
        Some(format_display_windows_path(&server_xml_pb))
    } else {
        None
    };

    let primary_http = connectors.iter().find(|c| {
        !c.protocol.to_lowercase().contains("ajp") && c.scheme.eq_ignore_ascii_case("http")
    });
    let primary_conn = primary_http.or_else(|| {
        connectors
            .iter()
            .find(|c| !c.protocol.to_lowercase().contains("ajp"))
    });

    let http_protocol = primary_conn.map(|c| c.protocol.clone());
    let http_port = primary_conn.map(|c| c.port.clone());
    let https_redirect_port = primary_conn
        .and_then(|c| c.redirect_port.clone())
        .or_else(|| {
            connectors
                .iter()
                .find(|c| c.scheme.eq_ignore_ascii_case("https"))
                .map(|c| c.port.clone())
        })
        .or_else(|| connectors.iter().find_map(|c| c.redirect_port.clone()));

    let configured_url = primary_conn
        .map(|c| c.url.clone())
        .or_else(|| connectors.first().map(|c| c.url.clone()));
    let manager_url = configured_url
        .as_deref()
        .map(|u| format!("{}/manager/html", u.trim_end_matches('/')));
    let host_manager_url = configured_url
        .as_deref()
        .map(|u| format!("{}/host-manager/html", u.trim_end_matches('/')));

    // 2. Parse conf/Catalina/<host>/*.xml (active host first, then server.xml, then localhost fallback)
    let mut seen_ctx_paths: HashSet<String> = HashSet::new();
    let mut catalina_dirs = vec![context_xml_base.unwrap_or_else(|| tc_dir.join("conf").join(&engine_name).join(&host_name))];
    if !host_name.eq_ignore_ascii_case("localhost") {
        catalina_dirs.push(tc_dir.join("conf").join(&engine_name).join("localhost"));
    }
    let mut seen_ctx_files = HashSet::new();
    for (dir_idx, c_dir) in catalina_dirs.into_iter().enumerate() {
        if dir_idx == 1 {
            for (path, doc_base, source) in server_xml_contexts.drain(..) {
                if seen_ctx_paths.insert(path.to_lowercase()) {
                    raw_contexts.push((path, doc_base, source));
                }
            }
        }
        if let Ok(rd) = fs::read_dir(&c_dir) {
            let mut xml_files: Vec<PathBuf> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("xml"))
                            .unwrap_or(false)
                })
                .collect();
            xml_files.sort();
            for xml_pb in xml_files {
                let canon_key = xml_pb.to_string_lossy().to_lowercase();
                if !seen_ctx_files.insert(canon_key) {
                    continue;
                }
                let stem = xml_pb.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
                let ctx_path = context_path_from_xml_stem(stem);
                let mut doc_base = None;
                if let Ok(bytes) = fs::read(&xml_pb) {
                    let (raw, _) = detect_and_decode_text(&bytes);
                    let clean = strip_xml_comments(&raw);
                    if let Some(ctx_tag) = extract_xml_tags(&clean, "Context").into_iter().next() {
                        // Tomcat derives the deployed path from the XML filename, not its path attribute.
                        doc_base =
                            extract_xml_attr(&ctx_tag, "docBase").filter(|s| !s.trim().is_empty());
                    }
                }
                if !seen_ctx_paths.insert(ctx_path.to_lowercase()) {
                    continue;
                }
                let rel_source = xml_pb.strip_prefix(&tc_dir).map(|path| path.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| format_display_windows_path(&xml_pb));
                raw_contexts.push((ctx_path, doc_base, rel_source));
            }
        }
    }
    for (path, doc_base, source) in server_xml_contexts.drain(..) {
        if seen_ctx_paths.insert(path.to_lowercase()) {
            raw_contexts.push((path, doc_base, source));
        }
    }

    // 3. Parse conf/tomcat-users.xml (and inspect comment blocks)
    let mut roles: Vec<String> = Vec::new();
    let mut role_seen = HashSet::new();
    let mut users: Vec<TomcatUserEntry> = Vec::new();
    let mut commented_roles_count = 0usize;
    let mut commented_users_count = 0usize;

    let tomcat_users_pb = tc_dir.join("conf").join("tomcat-users.xml");
    let tomcat_users_path = if tomcat_users_pb.is_file() {
        if let Ok(bytes) = fs::read(&tomcat_users_pb) {
            let (raw, _) = detect_and_decode_text(&bytes);
            let clean = strip_xml_comments(&raw);
            for role_tag in extract_xml_tags(&clean, "role") {
                if let Some(rname) =
                    extract_xml_attr(&role_tag, "rolename").filter(|s| !s.is_empty())
                {
                    if role_seen.insert(rname.to_lowercase()) {
                        roles.push(rname);
                    }
                }
            }
            for user_tag in extract_xml_tags(&clean, "user") {
                let Some(username) =
                    extract_xml_attr(&user_tag, "username").filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let password = extract_xml_attr(&user_tag, "password").unwrap_or_default();
                let roles_raw = extract_xml_attr(&user_tag, "roles").unwrap_or_default();
                let user_roles: Vec<String> = roles_raw
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect();
                for r in &user_roles {
                    if role_seen.insert(r.to_lowercase()) {
                        roles.push(r.clone());
                    }
                }
                users.push(TomcatUserEntry {
                    username,
                    password,
                    roles: user_roles,
                });
            }

            for block in extract_xml_comment_blocks(&raw) {
                commented_roles_count += extract_xml_tags(&block, "role").len();
                commented_users_count += extract_xml_tags(&block, "user").len();
            }
        }
        Some(format_display_windows_path(&tomcat_users_pb))
    } else {
        None
    };
    let has_commented_users_or_roles = commented_roles_count > 0 || commented_users_count > 0;

    // 4. Inspect project ssoclient.properties
    let proj_pb = clean_proj.as_deref().map(Path::new).filter(|p| p.is_dir());
    let proj_norm = proj_pb.map(|p| normalize_fs_compare(&p.to_string_lossy()));
    let proj_name_lower = proj_pb
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_lowercase());

    let mut sso_properties_found = false;
    let mut sso_portal_domain: Option<String> = None;
    let mut sso_portal_context_path: Option<String> = None;
    if let Some(bp) = proj_pb {
        if let Some(sso_pb) = find_sso_client_properties_file(bp) {
            sso_properties_found = true;
            let map = parse_properties_lowercased(&sso_pb);
            sso_portal_domain = map
                .get("portaldomain")
                .map(|s| s.trim().trim_end_matches('/').to_string())
                .filter(|s| !s.is_empty());
            sso_portal_context_path = map
                .get("portalcontextpath")
                .map(|s| normalize_context_path(s))
                .filter(|s| !s.is_empty());
        }
    }
    let sso_full_url = match (&sso_portal_domain, &sso_portal_context_path) {
        (Some(dom), Some(ctx)) => Some(format!("{}{}", dom.trim_end_matches('/'), ctx)),
        (Some(dom), None) => Some(dom.clone()),
        _ => None,
    };

    // 5. Scan <appBase> (webapps) for additional deployed apps (directories before .war, deduplicated)
    let app_base_dir = if Path::new(&app_base).is_absolute() {
        PathBuf::from(&app_base)
    } else {
        tc_dir.join(&app_base)
    };
    if let Ok(rd) = fs::read_dir(&app_base_dir) {
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        entries.sort_by(|a, b| b.is_dir().cmp(&a.is_dir()).then_with(|| a.cmp(b)));
        for entry_pb in entries {
            let is_dir = entry_pb.is_dir();
            let is_war = entry_pb.is_file()
                && entry_pb
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("war"))
                    .unwrap_or(false);
            if !is_dir && !is_war {
                continue;
            }
            let Some(stem) = entry_pb.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let ctx_path = context_path_from_xml_stem(stem);
            if !seen_ctx_paths.insert(ctx_path.to_lowercase()) {
                continue;
            }
            let doc_disp = format_display_windows_path(&entry_pb);
            raw_contexts.push((ctx_path, Some(doc_disp), app_base.clone()));
        }
    }

    // 6. Match contexts against current project and filter out unnecessary Tomcat default apps
    let sso_ctx_norm = sso_portal_context_path.as_deref();
    let mut contexts: Vec<TomcatContextEntry> = Vec::with_capacity(raw_contexts.len());
    let mut best_match_idx: Option<usize> = None;
    let mut best_match_is_docbase = false;

    for (path, doc_base, source) in raw_contexts {
        let (matched, by_docbase) = does_context_match_project(
            &path,
            doc_base.as_deref(),
            &tc_dir,
            &app_base,
            proj_norm.as_deref(),
            proj_name_lower.as_deref(),
            sso_ctx_norm,
        );
        if project_path.is_some() && is_unnecessary_builtin_tomcat_context(
            &path,
            doc_base.as_deref(),
            &tc_dir,
            &app_base,
            matched,
        ) {
            continue;
        }
        let idx = contexts.len();
        if matched && (best_match_idx.is_none() || (by_docbase && !best_match_is_docbase)) {
            best_match_idx = Some(idx);
            best_match_is_docbase = by_docbase;
        }
        contexts.push(TomcatContextEntry {
            path,
            doc_base,
            source,
            matches_project: matched,
        });
    }

    let (
        project_loaded_in_context,
        matched_context_path,
        matched_context_source,
        matched_context_doc_base,
        project_context_url,
    ) = if let Some(idx) = best_match_idx {
        let m = &contexts[idx];
        let proj_url = configured_url.as_ref().map(|base| {
            if m.path == "/" {
                base.clone()
            } else {
                format!("{}{}", base.trim_end_matches('/'), m.path)
            }
        });
        (
            true,
            Some(m.path.clone()),
            Some(m.source.clone()),
            m.doc_base.clone(),
            proj_url,
        )
    } else {
        (false, None, None, None, None)
    };

    // 7. Simplified Rule: Check IP/Host of ssoclient.properties against Tomcat Host/IP
    let (sso_mapping_status, sso_mapping_ok, sso_mapping_detail) = if proj_pb.is_none() {
        (
            "NOT_CONFIGURED".to_string(),
            false,
            "Open a Web project to check ssoclient.properties IP/Host.".to_string(),
        )
    } else if !sso_properties_found {
        (
            "NOT_CONFIGURED".to_string(),
            false,
            "ssoclient.properties was not found in the current project.".to_string(),
        )
    } else {
        let tc_host_ip = configured_url
            .as_deref()
            .and_then(extract_host_or_ip)
            .unwrap_or_else(|| host_name.to_lowercase());
        match sso_portal_domain.as_deref().and_then(extract_host_or_ip) {
            Some(sso_host_ip) => {
                if hosts_or_ips_match(&sso_host_ip, &tc_host_ip) {
                    (
                        "OK".to_string(),
                        true,
                        format!("IP/Host matched: {} == {}", sso_host_ip, tc_host_ip),
                    )
                } else {
                    (
                        "MISMATCH".to_string(),
                        false,
                        format!(
                            "IP/Host mismatch: ssoclient '{}' != Tomcat '{}'",
                            sso_host_ip, tc_host_ip
                        ),
                    )
                }
            }
            None => (
                "MISMATCH".to_string(),
                false,
                "PortalDomain IP/Host is missing in ssoclient.properties".to_string(),
            ),
        }
    };

    TomcatInspection {
        path_selected: true,
        valid_tomcat_dir: true,
        tomcat_path: Some(tc_display),
        runtime_name,
        server_xml_path,
        tomcat_users_path,
        host_name,
        app_base,
        http_protocol,
        http_port,
        https_redirect_port,
        connectors,
        configured_url,
        manager_url,
        host_manager_url,
        roles,
        users,
        has_commented_users_or_roles,
        commented_roles_count,
        commented_users_count,
        contexts,
        project_loaded_in_context,
        matched_context_path,
        matched_context_source,
        matched_context_doc_base,
        project_context_url,
        sso_properties_found,
        sso_portal_domain,
        sso_portal_context_path,
        sso_full_url,
        sso_mapping_status,
        sso_mapping_ok,
        sso_mapping_detail,
        error_message: None,
    }
}

/// Uncomment `<role>` and `<user>` definitions inside commented blocks in `conf/tomcat-users.xml`
/// (or insert default manager/admin roles & user if none exist).
fn set_xml_attribute(tag: &str, name: &str, value: &str) -> String {
    if extract_xml_attr(tag, name).is_some() { return replace_xml_attr_in_tag(tag, name, value).0; }
    let index = tag.rfind("/>").or_else(|| tag.rfind('>')).unwrap_or(tag.len());
    format!("{} {}=\"{}\"{}", &tag[..index], name, value, &tag[index..])
}

pub fn activate_tomcat_users(tomcat_path: &str) -> Result<String, String> {
    let root = PathBuf::from(tomcat_path.trim().trim_matches('"'));
    let path = root.join("conf").join("tomcat-users.xml");
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    let (raw, encoding) = detect_and_decode_text(&bytes);
    let roles = ["manager-gui", "manager-script", "manager-jmx", "manager-status", "admin-gui", "admin-script"];
    let mut updated = raw.clone();
    let active = strip_xml_comments(&raw);
    let mut names: HashSet<String> = extract_xml_tags(&active, "user").iter().filter_map(|tag| extract_xml_attr(tag, "username")).collect();
    let mut additions = Vec::new();
    for role in roles {
        if !extract_xml_tags(&active, "role").iter().any(|tag| extract_xml_attr(tag, "rolename").as_deref() == Some(role)) {
            additions.push(format!("  <role rolename=\"{}\"/>", role));
        }
    }
    for block in extract_xml_comment_blocks(&raw) {
        for tag in extract_xml_tags(&block, "user") {
            if let Some(name) = extract_xml_attr(&tag, "username") {
                if names.insert(name) { additions.push(tag.replace("<must-be-changed>", "tomcat")); }
            }
        }
    }
    if names.is_empty() { additions.push("<user username=\"admin\" password=\"admin\" roles=\"manager-gui\"/>".to_string()); }
    let close = updated.rfind("</tomcat-users>").ok_or("Invalid tomcat-users.xml")?;
    if !additions.is_empty() { updated.insert_str(close, &format!("{}\n", additions.join("\n"))); }
    for tag in extract_xml_tags(&strip_xml_comments(&updated), "user") {
        let existing = extract_xml_attr(&tag, "roles").unwrap_or_default();
        let mut combined: Vec<String> = existing.split(',').map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect();
        for role in roles { if !combined.iter().any(|value| value == role) { combined.push(role.to_string()); } }
        updated = updated.replace(&tag, &set_xml_attribute(&tag, "roles", &combined.join(",")));
    }
    if updated != raw { fs::write(&path, encode_text(&updated, detect_xml_declared_encoding(&raw, encoding))?).map_err(|e| e.to_string())?; }
    let mut manager_contexts = vec![root.join("webapps/manager/META-INF/context.xml"), root.join("webapps/host-manager/META-INF/context.xml")];
    if let Ok(hosts) = fs::read_dir(root.join("conf/Catalina")) {
        for host in hosts.filter_map(Result::ok) { for name in ["manager.xml", "host-manager.xml"] { manager_contexts.push(host.path().join(name)); } }
    }
    for context in manager_contexts.into_iter().filter(|path| path.is_file()) {
        let bytes = fs::read(&context).map_err(|e| e.to_string())?;
        let (raw, encoding) = detect_and_decode_text(&bytes);
        let mut updated = raw.clone();
        for tag in extract_xml_tags(&strip_xml_comments(&raw), "Valve") {
            let class = extract_xml_attr(&tag, "className").unwrap_or_default();
            let extra = if class.ends_with("RemoteCIDRValve") { "127.0.0.0/8,::1/128,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16" }
                else if class.ends_with("RemoteAddrValve") { "127\\.\\d+\\.\\d+\\.\\d+|::1|0:0:0:0:0:0:0:1|10\\.\\d+\\.\\d+\\.\\d+|172\\.(1[6-9]|2[0-9]|3[01])\\.\\d+\\.\\d+|192\\.168\\.\\d+\\.\\d+" } else { continue; };
            let old = extract_xml_attr(&tag, "allow").unwrap_or_default();
            let delimiter = if class.ends_with("RemoteCIDRValve") { "," } else { "|" };
            let allowed = if old.contains(extra) { old } else if old.is_empty() { extra.to_string() } else { format!("{}{}{}", old, delimiter, extra) };
            updated = updated.replace(&tag, &set_xml_attribute(&tag, "allow", &allowed));
        }
        if updated != raw { fs::write(&context, encode_text(&updated, detect_xml_declared_encoding(&raw, encoding))?).map_err(|e| e.to_string())?; }
    }
    Ok("Enabled Manager/admin roles for existing users and Manager access from loopback/private LAN. Restart Tomcat to apply.".to_string())
}

const MAX_TOMCAT_CMD_LOGS: usize = 2000;

struct TomcatProcessManager {
    state: String,
    running: bool,
    pid: Option<u32>,
    tomcat_path: Option<String>,
    url: Option<String>,
    run_seq: u64,
    logs: VecDeque<String>,
}

impl Default for TomcatProcessManager {
    fn default() -> Self {
        Self {
            state: "stopped".to_string(),
            running: false,
            pid: None,
            tomcat_path: None,
            url: None,
            run_seq: 0,
            logs: VecDeque::with_capacity(256),
        }
    }
}

fn tomcat_mgr() -> &'static Mutex<TomcatProcessManager> {
    static MGR: OnceLock<Mutex<TomcatProcessManager>> = OnceLock::new();
    MGR.get_or_init(|| Mutex::new(TomcatProcessManager::default()))
}

fn push_cmd_log(app: Option<&tauri::AppHandle>, line: String) {
    if let Ok(mut guard) = tomcat_mgr().lock() {
        if guard.logs.len() >= MAX_TOMCAT_CMD_LOGS {
            guard.logs.pop_front();
        }
        guard.logs.push_back(line.clone());
    }
    if let Some(handle) = app {
        let _ = handle.emit("tomcat-cmd-log", line);
    }
}

fn snapshot_cmd_status(message: impl Into<String>) -> TomcatCmdStatus {
    if let Ok(guard) = tomcat_mgr().lock() {
        TomcatCmdStatus {
            state: guard.state.clone(),
            running: guard.running,
            pid: guard.pid,
            tomcat_path: guard.tomcat_path.clone(),
            url: guard.url.clone(),
            message: message.into(),
            logs: guard.logs.iter().cloned().collect(),
        }
    } else {
        TomcatCmdStatus {
            state: "error".to_string(),
            running: false,
            pid: None,
            tomcat_path: None,
            url: None,
            message: message.into(),
            logs: Vec::new(),
        }
    }
}

pub fn get_tomcat_cmd_state() -> TomcatCmdStatus {
    snapshot_cmd_status("Ready")
}

pub fn clear_tomcat_cmd_logs() {
    if let Ok(mut guard) = tomcat_mgr().lock() {
        guard.logs.clear();
    }
}

fn resolve_java_home_for_tomcat() -> Option<String> {
    std::env::var("JAVA_HOME")
        .ok()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty() && Path::new(s).is_dir())
        .or_else(|| {
            let j_info = detect_java_env(None);
            j_info.java_exe.and_then(|exe| {
                Path::new(&exe)
                    .parent()
                    .and_then(|bin| bin.parent())
                    .map(|home| home.to_string_lossy().to_string())
            })
        })
}

fn decode_windows_cmd_bytes(bytes: &[u8]) -> String {
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.to_string();
    }
    let (decoded, _) = detect_and_decode_text(bytes);
    decoded
}

/// Create or update `<tomcat>/conf/Catalina/<host>/<context>.xml` (Eclipse Update Context style)
/// so projects like `mdw_corepkgkaikake-web` or `mdw_corepkgshiire-web` are mounted on Tomcat.
pub fn ensure_tomcat_context_for_project(
    tomcat_path: &str,
    project_path: &str,
    context_path: Option<&str>,
) -> Result<String, String> {
    let (_, msg) =
        ensure_tomcat_context_for_project_with_status(tomcat_path, project_path, context_path)?;
    Ok(msg)
}

pub fn ensure_tomcat_context_for_project_with_status(
    tomcat_path: &str,
    project_path: &str,
    _context_path: Option<&str>,
) -> Result<(bool, String), String> {
    let tc_clean = tomcat_path.trim().trim_matches('"').replace('\\', "/");
    let tc_dir = PathBuf::from(tc_clean.trim_end_matches('/').replace('/', "\\"));
    if !tc_dir.is_dir() {
        return Err(format!("Tomcat directory does not exist: {}", tomcat_path));
    }

    let proj_clean = project_path.trim().trim_matches('"').replace('\\', "/");
    let proj_dir = PathBuf::from(proj_clean.trim_end_matches('/').replace('/', "\\"));
    if !proj_dir.is_dir() {
        return Err(format!(
            "Project directory does not exist: {}",
            project_path
        ));
    }

    let sso_file = find_sso_client_properties_file(&proj_dir)
        .ok_or_else(|| "ssoclient.properties is required to determine PortalContextPath".to_string())?;
    let properties = parse_properties_lowercased(&sso_file);
    let raw_ctx = properties.get("portalcontextpath").map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "PortalContextPath is missing in ssoclient.properties".to_string())?;
    let ctx_path = normalize_context_path(raw_ctx);
    let xml_stem = ctx_path.trim_start_matches('/').replace('/', "#");
    let xml_filename = if xml_stem.is_empty() {
        "ROOT.xml".to_string()
    } else {
        format!("{}.xml", xml_stem)
    };

    let doc_base_dir = {
        let wc = proj_dir.join("WebContent");
        let maven_web = proj_dir.join("src").join("main").join("webapp");
        if wc.is_dir() {
            wc
        } else if maven_web.is_dir() {
            maven_web
        } else {
            proj_dir.clone()
        }
    };
    let doc_base_str = doc_base_dir.to_string_lossy().replace('\\', "/");

    let insp = inspect_tomcat_config(Some(&tc_clean), Some(&proj_clean));
    let mut host_names = vec![insp.host_name.clone()];
    if !insp.host_name.eq_ignore_ascii_case("localhost") {
        host_names.push("localhost".to_string());
    }

    let xml_body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Context docBase=\"{}\" path=\"{}\" reloadable=\"true\" />\r\n",
        doc_base_str, ctx_path
    );

    let mut written_paths = Vec::new();
    let mut any_changed = false;
    for host in host_names {
        let catalina_host_dir = tc_dir.join("conf").join("Catalina").join(&host);
        fs::create_dir_all(&catalina_host_dir).map_err(|e| {
            format!(
                "Failed to create Tomcat context directory {}: {}",
                catalina_host_dir.display(),
                e
            )
        })?;
        let ctx_file = catalina_host_dir.join(&xml_filename);
        let already_same = fs::read_to_string(&ctx_file)
            .map(|existing| existing == xml_body)
            .unwrap_or(false);
        if !already_same {
            fs::write(&ctx_file, xml_body.as_bytes()).map_err(|e| {
                format!(
                    "Failed to write Tomcat context file {}: {}",
                    ctx_file.display(),
                    e
                )
            })?;
            any_changed = true;
        }
        written_paths.push(ctx_file.to_string_lossy().replace('\\', "/"));
    }

    Ok((
        any_changed,
        format!(
            "Updated Tomcat Context {} (docBase={}) -> {}",
            ctx_path,
            doc_base_str,
            written_paths.join(", ")
        ),
    ))
}

fn xml_filename_from_context_path(ctx_path: &str) -> String {
    let norm = normalize_context_path(ctx_path);
    let stem = norm.trim_start_matches('/').replace('/', "#");
    if stem.is_empty() {
        "ROOT.xml".to_string()
    } else {
        format!("{}.xml", stem)
    }
}

/// Add or update a Tomcat Context entry (`conf/Catalina/<host>/<ctx>.xml`).
pub fn save_tomcat_context(
    tomcat_path: &str,
    context_path: &str,
    doc_base: &str,
    old_context_path: Option<&str>,
    old_source: Option<&str>,
) -> Result<String, String> {
    let tc_clean = tomcat_path.trim().trim_matches('"').replace('\\', "/");
    let tc_dir = PathBuf::from(tc_clean.trim_end_matches('/').replace('/', "\\"));
    if !tc_dir.is_dir() {
        return Err(format!("Tomcat directory does not exist: {}", tomcat_path));
    }

    let clean_doc_base = doc_base.trim().trim_matches('"').replace('\\', "/");
    if clean_doc_base.is_empty() {
        return Err("docBase cannot be empty.".to_string());
    }

    let norm_ctx = normalize_context_path(context_path);
    let xml_filename = xml_filename_from_context_path(&norm_ctx);

    let insp = inspect_tomcat_config(Some(&tc_clean), None);
    let host_name = insp.host_name;

    // If updating a Catalina XML whose path changed, remove the old XML file first
    if let (Some(old_ctx), Some(old_src)) = (
        old_context_path.map(str::trim).filter(|s| !s.is_empty()),
        old_source.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        if normalize_context_path(old_ctx).to_lowercase() != norm_ctx.to_lowercase()
            && old_src.starts_with("conf/Catalina/")
        {
            let old_file = tc_dir.join(old_src.replace('/', "\\"));
            if old_file.is_file() {
                let _ = fs::remove_file(&old_file);
            }
        }
    }

    let catalina_host_dir = tc_dir.join("conf").join("Catalina").join(&host_name);
    fs::create_dir_all(&catalina_host_dir).map_err(|e| {
        format!(
            "Failed to create Tomcat context directory {}: {}",
            catalina_host_dir.display(),
            e
        )
    })?;
    let ctx_file = catalina_host_dir.join(&xml_filename);
    let xml_body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<Context docBase=\"{}\" path=\"{}\" reloadable=\"true\" />\r\n",
        clean_doc_base, norm_ctx
    );
    fs::write(&ctx_file, xml_body.as_bytes()).map_err(|e| {
        format!(
            "Failed to write Tomcat context file {}: {}",
            ctx_file.display(),
            e
        )
    })?;

    Ok(format!(
        "Saved Tomcat Context {} (docBase={})",
        norm_ctx, clean_doc_base
    ))
}

/// Remove a Tomcat Context entry from `conf/Catalina/...`, `conf/server.xml`, or `webapps/`.
pub fn remove_tomcat_context(
    tomcat_path: &str,
    context_path: &str,
    source: &str,
) -> Result<String, String> {
    let tc_clean = tomcat_path.trim().trim_matches('"').replace('\\', "/");
    let tc_dir = PathBuf::from(tc_clean.trim_end_matches('/').replace('/', "\\"));
    if !tc_dir.is_dir() {
        return Err(format!("Tomcat directory does not exist: {}", tomcat_path));
    }

    let norm_ctx = normalize_context_path(context_path);
    let src_trim = source.trim();

    if src_trim.starts_with("conf/Catalina/") {
        let target_pb = tc_dir.join(src_trim.replace('/', "\\"));
        let cat_root = tc_dir.join("conf").join("Catalina");
        if let (Ok(canon_cat), Ok(canon_tgt)) =
            (fs::canonicalize(&cat_root), fs::canonicalize(&target_pb))
        {
            if canon_tgt.starts_with(&canon_cat) && canon_tgt.is_file() {
                fs::remove_file(&canon_tgt)
                    .map_err(|e| format!("Failed to remove '{}': {}", src_trim, e))?;
                return Ok(format!("Removed context {} ({})", norm_ctx, src_trim));
            }
        }
        return Err(format!("Context file not found: {}", src_trim));
    }

    if src_trim.eq_ignore_ascii_case("conf/server.xml") {
        let sx_pb = tc_dir.join("conf").join("server.xml");
        let bytes = fs::read(&sx_pb).map_err(|e| format!("Failed to read server.xml: {}", e))?;
        let (raw, det_enc) = detect_and_decode_text(&bytes);
        let target_enc = detect_xml_declared_encoding(&raw, det_enc);
        let mut out = raw.clone();
        let mut removed = false;
        for tag in extract_xml_tags(&raw, "Context") {
            let p = extract_xml_attr(&tag, "path")
                .map(|v| normalize_context_path(&v))
                .unwrap_or_else(|| "/".to_string());
            if p.eq_ignore_ascii_case(&norm_ctx) {
                if let Some(pos) = out.find(&tag) {
                    let end = pos + tag.len();
                    // Also remove optional </Context> closing tag if not self-closing
                    let after = &out[end..];
                    let full_end = if !tag.trim_end().ends_with("/>") {
                        if let Some(close_rel) = after.to_lowercase().find("</context>") {
                            end + close_rel + "</context>".len()
                        } else {
                            end
                        }
                    } else {
                        end
                    };
                    out.replace_range(pos..full_end, "");
                    removed = true;
                }
            }
        }
        if !removed {
            return Err(format!("Context {} not found in conf/server.xml", norm_ctx));
        }
        let encoded = encode_text(&out, target_enc)
            .or_else(|_| encode_text(&out, TextEncoding::Utf8))
            .map_err(|e| format!("Failed to encode server.xml: {}", e))?;
        fs::write(&sx_pb, encoded).map_err(|e| format!("Failed to write server.xml: {}", e))?;
        return Ok(format!("Removed context {} from conf/server.xml", norm_ctx));
    }

    // Otherwise remove matching folder / .war from appBase (e.g. webapps)
    let stem = if norm_ctx == "/" {
        "ROOT".to_string()
    } else {
        norm_ctx.trim_start_matches('/').replace('/', "#")
    };
    let app_base_dir = if Path::new(src_trim).is_absolute() {
        PathBuf::from(src_trim)
    } else {
        tc_dir.join(src_trim)
    };
    let mut removed_any = false;
    let dir_cand = app_base_dir.join(&stem);
    if dir_cand.is_dir() {
        fs::remove_dir_all(&dir_cand)
            .map_err(|e| format!("Failed to remove '{}': {}", dir_cand.display(), e))?;
        removed_any = true;
    }
    let war_cand = app_base_dir.join(format!("{}.war", stem));
    if war_cand.is_file() {
        fs::remove_file(&war_cand)
            .map_err(|e| format!("Failed to remove '{}': {}", war_cand.display(), e))?;
        removed_any = true;
    }
    if removed_any {
        Ok(format!("Removed context {} from {}", norm_ctx, src_trim))
    } else {
        Err(format!(
            "Could not locate context {} in {}",
            norm_ctx, src_trim
        ))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TomcatStartedReadyPayload {
    pub url: String,
    pub pid: Option<u32>,
    pub tomcat_path: Option<String>,
}

fn spawn_pipe_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    app: tauri::AppHandle,
    is_err: bool,
    startup_emitted: Arc<AtomicBool>,
    base_url: String,
    pid: u32,
    tomcat_path: String,
    run_seq: u64,
) {
    std::thread::spawn(move || {
        let mut br = BufReader::new(reader);
        let mut buf = Vec::with_capacity(512);
        loop {
            buf.clear();
            match br.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let (decoded, _) = detect_and_decode_text(&buf);
                    let clean = decoded.trim_end_matches(&['\r', '\n'][..]).to_string();
                    let line = if is_err && !clean.is_empty() && !clean.starts_with('[') {
                        clean
                    } else {
                        clean
                    };
                    let lower = line.to_lowercase();
                    let is_startup_done = lower.contains("server startup in");
                    let failed = ["failed to start", "startup failed", "failed to initialize", "address already in use", "error deploying", "one or more listeners failed", "one or more filters failed"].iter().any(|text| lower.contains(text));
                    let changed = if let Ok(mut guard) = tomcat_mgr().lock() {
                        if guard.run_seq != run_seq || !guard.running || guard.state == "stopping" { false }
                        else if failed { guard.state = "error".to_string(); true }
                        else if is_startup_done && guard.state == "pending" { guard.state = "running".to_string(); true }
                        else { false }
                    } else { false };
                    if changed { let _ = app.emit("tomcat-cmd-status", snapshot_cmd_status(if failed { "Tomcat startup/deployment failed. Check LOG." } else { "Tomcat startup completed." })); }
                    push_cmd_log(Some(&app), line);
                    if is_startup_done && tomcat_mgr().lock().map(|g| g.run_seq == run_seq && g.state == "running").unwrap_or(false) && !startup_emitted.swap(true, Ordering::SeqCst) {
                        let _ = app.emit(
                            "tomcat-started-ready",
                            TomcatStartedReadyPayload {
                                url: base_url.clone(),
                                pid: Some(pid),
                                tomcat_path: Some(tomcat_path.clone()),
                            },
                        );
                    }
                }
            }
        }
    });
}

/// Start local Apache Tomcat in the background (`catalina.bat run`, hidden window)
/// and stream stdout/stderr to the embedded CMD console.
pub fn start_tomcat_background(app: tauri::AppHandle, tomcat_path: Option<&str>) -> Result<TomcatCmdStatus, String> {
    let result = start_tomcat_background_inner(app.clone(), tomcat_path);
    if let Err(ref error) = result {
        if let Ok(mut guard) = tomcat_mgr().lock() { if !guard.running { guard.state = "error".to_string(); } }
        let _ = app.emit("tomcat-cmd-status", snapshot_cmd_status(error.clone()));
    }
    result
}

// Ensure every context shown from localhost is available to the configured Host.
fn prepare_loaded_contexts(tc_dir: &Path, host_name: &str) -> Result<usize, String> {
    let server = tc_dir.join("conf").join("server.xml");
    let bytes = fs::read(&server).map_err(|e| e.to_string())?;
    let (raw, encoding) = detect_and_decode_text(&bytes);
    let clean = strip_xml_comments(&raw);
    let host = extract_xml_tags(&clean, "Host").into_iter()
        .find(|tag| extract_xml_attr(tag, "name").as_deref() == Some(host_name))
        .ok_or("Configured Tomcat Host was not found")?;
    let engine = extract_xml_tags(&clean, "Engine").first().and_then(|tag| extract_xml_attr(tag, "name")).unwrap_or_else(|| "Catalina".to_string());
    let target = extract_xml_attr(&host, "xmlBase").filter(|path| !path.is_empty()).map(|path| {
        let path = PathBuf::from(path); if path.is_absolute() { path } else { tc_dir.join(path) }
    }).unwrap_or_else(|| tc_dir.join("conf").join(&engine).join(host_name));
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let source = tc_dir.join("conf").join("Catalina").join("localhost");
    if source.is_dir() && source != target {
        for entry in fs::read_dir(&source).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if !path.is_file() || !path.extension().map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("xml")).unwrap_or(false) { continue; }
            let destination = target.join(path.file_name().ok_or("Invalid context filename")?);
            // Active-host definitions take precedence, matching the Context Loaded list.
            if !destination.exists() { fs::copy(&path, &destination).map_err(|e| format!("Cannot load {}: {}", path.display(), e))?; }
        }
    }
    let (host_updated, _) = replace_xml_attr_in_tag(&host, "deployOnStartup", "true");
    let (host_updated, _) = replace_xml_attr_in_tag(&host_updated, "deployXML", "true");
    if host_updated != host {
        let updated = raw.replace(&host, &host_updated);
        fs::write(&server, encode_text(&updated, detect_xml_declared_encoding(&raw, encoding))?).map_err(|e| e.to_string())?;
    }
    Ok(fs::read_dir(&target).map_err(|e| e.to_string())?.filter_map(Result::ok)
        .filter(|entry| entry.path().is_file() && entry.path().extension().map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("xml")).unwrap_or(false)).count())
}

fn start_tomcat_background_inner(
    app: tauri::AppHandle,
    tomcat_path: Option<&str>,
) -> Result<TomcatCmdStatus, String> {
    {
        let guard = tomcat_mgr()
            .lock()
            .map_err(|_| "Failed to lock Tomcat process manager.".to_string())?;
        if guard.running {
            return Ok(TomcatCmdStatus {
                state: guard.state.clone(),
                running: true,
                pid: guard.pid,
                tomcat_path: guard.tomcat_path.clone(),
                url: guard.url.clone(),
                message: "Apache Tomcat is already running.".to_string(),
                logs: guard.logs.iter().cloned().collect(),
            });
        }
    }

    let tc_str = tomcat_path
        .map(|s| s.trim().trim_matches('"').replace('\\', "/"))
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| detect_local_tomcat(""))
        .ok_or_else(|| {
            "Apache Tomcat folder is not selected. Please select it first.".to_string()
        })?;

    let tc_dir = PathBuf::from(tc_str.replace('/', "\\"));
    let bin_dir = tc_dir.join("bin");
    let catalina_bat = bin_dir.join("catalina.bat");
    if !catalina_bat.is_file() {
        return Err(format!(
            "Tomcat catalina.bat not found at {}",
            catalina_bat.display()
        ));
    }

    let insp = inspect_tomcat_config(Some(&tc_str), None);
    let port_u16: u16 = insp
        .http_port
        .as_deref()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(8080);
    let url = insp
        .configured_url
        .clone()
        .unwrap_or_else(|| format!("http://localhost:{}", port_u16));

    let probe_addr = format!("127.0.0.1:{}", port_u16);
    if let Ok(sock) = probe_addr.parse() {
        if TcpStream::connect_timeout(&sock, Duration::from_millis(300)).is_ok() {
            let warn_line = format!(
                "[WEB HELPER] Port {} is already in use ({}). Stop the external instance first.",
                port_u16, url
            );
            push_cmd_log(Some(&app), warn_line.clone());
            return Err(warn_line);
        }
    }

    activate_tomcat_users(&tc_str)?;
    let context_count = prepare_loaded_contexts(&tc_dir, &insp.host_name)?;
    push_cmd_log(Some(&app), format!("[WEB HELPER] Loading all {} context XML(s) for Host {} (including Catalina/localhost).", context_count, insp.host_name));
    let java_home_env = resolve_java_home_for_tomcat();
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/C", "catalina.bat", "run"])
        .current_dir(&bin_dir)
        .env("CATALINA_HOME", &tc_dir)
        .env("CATALINA_BASE", &tc_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(ref jh) = java_home_env {
        cmd.env("JAVA_HOME", jh);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start Apache Tomcat: {}", e))?;
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let my_seq = {
        let mut guard = tomcat_mgr()
            .lock()
            .map_err(|_| "Failed to lock Tomcat process manager.".to_string())?;
        guard.run_seq += 1;
        guard.running = true;
        guard.state = "pending".to_string();
        guard.pid = Some(pid);
        guard.tomcat_path = Some(tc_str.clone());
        guard.url = Some(url.clone());
        guard.run_seq
    };

    push_cmd_log(
        Some(&app),
        format!(
            "[WEB HELPER] Starting Apache Tomcat ({}, PID {}) at {}...",
            insp.runtime_name, pid, url
        ),
    );
    let status = snapshot_cmd_status(format!(
        "Starting Apache Tomcat ({}) at {}; waiting for startup completion.",
        insp.runtime_name, url
    ));
    let _ = app.emit("tomcat-cmd-status", status.clone());

    let startup_emitted = Arc::new(AtomicBool::new(false));
    if let Some(out) = stdout {
        spawn_pipe_reader(
            out,
            app.clone(),
            false,
            Arc::clone(&startup_emitted),
            url.clone(),
            pid,
            tc_str.clone(),
            my_seq,
        );
    }
    if let Some(err) = stderr {
        spawn_pipe_reader(
            err,
            app.clone(),
            true,
            Arc::clone(&startup_emitted),
            url.clone(),
            pid,
            tc_str.clone(),
            my_seq,
        );
    }

    std::thread::spawn(move || {
        let exit_res = child.wait();
        let should_emit = {
            if let Ok(mut guard) = tomcat_mgr().lock() {
                if guard.run_seq == my_seq && guard.running {
                    guard.state = if guard.state == "stopping" { "stopped" } else { "error" }.to_string();
                    guard.running = false;
                    guard.pid = None;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if should_emit {
            let code_msg = match exit_res {
                Ok(st) => format!("[WEB HELPER] Tomcat process exited ({}).", st),
                Err(e) => format!("[WEB HELPER] Tomcat process ended ({}).", e),
            };
            push_cmd_log(Some(&app), code_msg.clone());
            let ended_status = snapshot_cmd_status(code_msg);
            let _ = app.emit("tomcat-cmd-status", ended_status);
        }
    });

    Ok(status)
}

pub(crate) fn parse_tomcat_shutdown_config(tomcat_dir: &Path) -> Option<(u16, String)> {
    let sx = tomcat_dir.join("conf").join("server.xml");
    let bytes = fs::read(&sx).ok()?;
    let (raw, _) = detect_and_decode_text(&bytes);
    let clean = strip_xml_comments(&raw);
    let server_tag = extract_xml_tags(&clean, "Server").into_iter().next()?;
    let port_val = extract_xml_attr(&server_tag, "port")
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(8005);
    if port_val <= 0 || port_val > u16::MAX as i32 {
        return None;
    }
    let shutdown_cmd = extract_xml_attr(&server_tag, "shutdown")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SHUTDOWN".to_string());
    Some((port_val as u16, shutdown_cmd))
}

fn send_tomcat_tcp_shutdown(port: u16, shutdown_cmd: &str) -> bool {
    let Ok(addr) = format!("127.0.0.1:{}", port).parse::<std::net::SocketAddr>() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    if stream.write_all(shutdown_cmd.as_bytes()).is_err() {
        return false;
    }
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    true
}

/// Stop the background managed Apache Tomcat process cleanly.
pub fn stop_tomcat_background(app: Option<&tauri::AppHandle>) -> Result<TomcatCmdStatus, String> {
    let (was_running, pid_opt, tc_opt, cur_seq) = {
        let guard = tomcat_mgr()
            .lock()
            .map_err(|_| "Failed to lock Tomcat process manager.".to_string())?;
        (
            guard.running,
            guard.pid,
            guard.tomcat_path.clone(),
            guard.run_seq,
        )
    };

    if !was_running {
        return Ok(snapshot_cmd_status("Apache Tomcat is not running."));
    }

    if let Ok(mut guard) = tomcat_mgr().lock() { guard.state = "stopping".to_string(); }
    if let Some(handle) = app { let _ = handle.emit("tomcat-cmd-status", snapshot_cmd_status("Stopping Tomcat...")); }
    push_cmd_log(
        app,
        format!(
            "[WEB HELPER] Stopping Apache Tomcat (PID {})...",
            pid_opt
                .map(|p| p.to_string())
                .unwrap_or_else(|| "?".to_string())
        ),
    );

    if let Some(ref tc_str) = tc_opt {
        let tc_dir = PathBuf::from(tc_str.replace('/', "\\"));
        let sent_tcp = parse_tomcat_shutdown_config(&tc_dir)
            .map(|(port, cmd)| send_tomcat_tcp_shutdown(port, &cmd))
            .unwrap_or(false);

        if !sent_tcp {
            let bin_dir = tc_dir.join("bin");
            if bin_dir.join("catalina.bat").is_file() {
                let mut stop_cmd = Command::new("cmd.exe");
                stop_cmd
                    .args(["/C", "catalina.bat", "stop"])
                    .current_dir(&bin_dir)
                    .env("CATALINA_HOME", &tc_dir)
                    .env("CATALINA_BASE", &tc_dir)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Some(jh) = resolve_java_home_for_tomcat() {
                    stop_cmd.env("JAVA_HOME", jh);
                }
                #[cfg(windows)]
                {
                    const CREATE_NO_WINDOW: u32 = 0x08000000;
                    stop_cmd.creation_flags(CREATE_NO_WINDOW);
                }
                if let Ok(mut stop_child) = stop_cmd.spawn() {
                    std::thread::spawn(move || {
                        let _ = stop_child.wait();
                    });
                }
            }
        }
    }

    let mut exited_cleanly = false;
    for _ in 0..40 {
        let still_running = tomcat_mgr()
            .lock()
            .map(|g| g.running && g.run_seq == cur_seq)
            .unwrap_or(false);
        if !still_running {
            exited_cleanly = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    if !exited_cleanly {
        if let Some(pid) = pid_opt {
            #[cfg(windows)]
            {
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
            }
        }
    }

    if let Ok(mut guard) = tomcat_mgr().lock() {
        if guard.run_seq == cur_seq {
            guard.run_seq += 1;
            guard.state = "stopped".to_string();
            guard.running = false;
            guard.pid = None;
        }
    }

    push_cmd_log(app, "[WEB HELPER] Apache Tomcat stopped.".to_string());
    let status = snapshot_cmd_status("Apache Tomcat stopped.");
    if let Some(handle) = app {
        let _ = handle.emit("tomcat-cmd-status", status.clone());
    }
    Ok(status)
}

/// Kill any running managed Tomcat process tree when the application exits.
pub fn kill_managed_tomcat_sync() {
    let pid_opt = tomcat_mgr().lock().ok().and_then(|mut g| {
        let p = if g.running { g.pid } else { None };
        g.run_seq += 1;
        g.running = false;
        g.pid = None;
        p
    });
    if let Some(pid) = pid_opt {
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
    }
}

/// Detect the primary outbound IPv4 address of the current machine.
pub fn detect_local_machine_ip() -> Result<String, String> {
    for target in ["8.8.8.8:80", "1.1.1.1:80", "10.255.255.255:1"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    let ip = addr.ip();
                    if ip.is_ipv4() && !ip.is_loopback() && !ip.is_unspecified() {
                        return Ok(ip.to_string());
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps = "(Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' -and $_.PrefixOrigin -ne 'WellKnown' } | Select-Object -First 1 -ExpandProperty IPAddress)";
        if let Ok(out) = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let candidate = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !candidate.is_empty() && candidate.parse::<std::net::Ipv4Addr>().is_ok() {
                return Ok(candidate);
            }
        }
    }

    Err("Could not detect a non-loopback local IPv4 address on this machine.".to_string())
}

fn rewrite_server_xml_host_and_address(xml: &str, target_ip: &str) -> (String, bool) {
    let mut out = String::with_capacity(xml.len() + 32);
    let mut cursor = 0usize;
    let mut changed = false;

    while cursor < xml.len() {
        if let Some(rel_comment) = xml[cursor..].find("<!--") {
            let c_start = cursor + rel_comment;
            let segment = &xml[cursor..c_start];
            let (updated_seg, seg_changed) = rewrite_server_xml_segment(segment, target_ip);
            out.push_str(&updated_seg);
            if seg_changed {
                changed = true;
            }
            let after = &xml[c_start + 4..];
            if let Some(rel_end) = after.find("-->") {
                let c_end = c_start + 4 + rel_end + 3;
                out.push_str(&xml[c_start..c_end]);
                cursor = c_end;
            } else {
                out.push_str(&xml[c_start..]);
                cursor = xml.len();
            }
        } else {
            let (updated_seg, seg_changed) = rewrite_server_xml_segment(&xml[cursor..], target_ip);
            out.push_str(&updated_seg);
            if seg_changed {
                changed = true;
            }
            break;
        }
    }

    (out, changed)
}

fn rewrite_server_xml_segment(segment: &str, target_ip: &str) -> (String, bool) {
    let mut out = String::with_capacity(segment.len() + 16);
    let mut cursor = 0usize;
    let mut changed = false;

    while let Some(rel_lt) = segment[cursor..].find('<') {
        let lt = cursor + rel_lt;
        out.push_str(&segment[cursor..lt]);
        let Some(rel_gt) = segment[lt..].find('>') else {
            out.push_str(&segment[lt..]);
            return (out, changed);
        };
        let gt = lt + rel_gt + 1;
        let tag = &segment[lt..gt];
        let tag_lower = tag.to_lowercase();

        if tag_lower.starts_with("<engine ") || tag_lower.starts_with("<engine\t") {
            let (new_tag, c) = replace_xml_attr_in_tag(tag, "defaultHost", target_ip);
            if c {
                changed = true;
            }
            out.push_str(&new_tag);
        } else if tag_lower.starts_with("<host ") || tag_lower.starts_with("<host\t") {
            let (new_tag, c) = replace_xml_attr_in_tag(tag, "name", target_ip);
            if c {
                changed = true;
            }
            out.push_str(&new_tag);
        } else if tag_lower.starts_with("<connector ") || tag_lower.starts_with("<connector\t") {
            if extract_xml_attr(tag, "address").is_some() {
                let bind_addr =
                    if target_ip.eq_ignore_ascii_case("localhost") || target_ip == "127.0.0.1" {
                        target_ip
                    } else {
                        // Bind all interfaces so external machines can connect on the LAN/VPN IP
                        "0.0.0.0"
                    };
                let (new_tag, c) = replace_xml_attr_in_tag(tag, "address", bind_addr);
                if c {
                    changed = true;
                }
                out.push_str(&new_tag);
            } else {
                out.push_str(tag);
            }
        } else {
            out.push_str(tag);
        }
        cursor = gt;
    }
    if cursor < segment.len() {
        out.push_str(&segment[cursor..]);
    }
    (out, changed)
}

fn replace_url_host_preserving_port_and_path(
    val: &str,
    old_hosts: &[&str],
    new_ip: &str,
) -> (String, bool) {
    let mut updated = val.to_string();
    let mut changed = false;
    for old_h in old_hosts {
        let oh = old_h.trim();
        if oh.is_empty() || oh.eq_ignore_ascii_case(new_ip) {
            continue;
        }
        for scheme in ["http://", "https://"] {
            let needle = format!("{}{}", scheme, oh).to_lowercase();
            let lower = updated.to_lowercase();
            if let Some(pos) = lower.find(&needle) {
                let host_start = pos + scheme.len();
                let host_end = host_start + oh.len();
                let next_ok = updated
                    .as_bytes()
                    .get(host_end)
                    .map(|b| matches!(*b, b':' | b'/' | b'?' | b'#' | b' ' | b'\t'))
                    .unwrap_or(true);
                if next_ok {
                    let mut buf = String::with_capacity(updated.len() + new_ip.len());
                    buf.push_str(&updated[..host_start]);
                    buf.push_str(new_ip);
                    buf.push_str(&updated[host_end..]);
                    updated = buf;
                    changed = true;
                }
            }
        }
    }
    (updated, changed)
}

fn is_virtual_interface_name(name: &str) -> bool {
    let low = name.to_lowercase();
    [
        "vethernet",
        "wsl",
        "hyper-v",
        "docker",
        "vmware",
        "virtualbox",
        "vbox",
        "loopback",
        "teredo",
        "isatap",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

/// List all active non-loopback IPv4 interfaces on the machine (labeled, non-virtual first) plus `localhost`.
pub fn list_network_interface_ips() -> Vec<NetworkInterfaceIp> {
    let primary_ip = detect_local_machine_ip().ok();
    let mut items: Vec<NetworkInterfaceIp> = Vec::new();
    let mut seen = HashSet::new();

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let ps = "Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' -and $_.PrefixOrigin -ne 'WellKnown' -and $_.AddressState -eq 'Preferred' } | ForEach-Object { \"$($_.InterfaceAlias)|$($_.IPAddress)\" }";
        if let Ok(out) = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let trimmed = line.trim();
                let Some((alias, ip)) = trimmed.split_once('|') else {
                    continue;
                };
                let ip_clean = ip.trim().to_string();
                let alias_clean = alias.trim().to_string();
                if ip_clean.is_empty()
                    || ip_clean.parse::<std::net::Ipv4Addr>().is_err()
                    || !seen.insert(ip_clean.to_lowercase())
                {
                    continue;
                }
                let is_primary = primary_ip
                    .as_deref()
                    .map(|p| p.eq_ignore_ascii_case(&ip_clean))
                    .unwrap_or(false);
                let is_virtual = is_virtual_interface_name(&alias_clean);
                items.push(NetworkInterfaceIp {
                    ip: ip_clean,
                    interface_name: alias_clean,
                    is_primary,
                    is_virtual,
                    port_reachable: false,
                });
            }
        }
    }

    if let Some(ref p_ip) = primary_ip {
        if seen.insert(p_ip.to_lowercase()) {
            items.push(NetworkInterfaceIp {
                ip: p_ip.clone(),
                interface_name: "Primary".to_string(),
                is_primary: true,
                is_virtual: false,
                port_reachable: false,
            });
        }
    }

    items.sort_by(|a, b| {
        a.is_virtual
            .cmp(&b.is_virtual)
            .then_with(|| b.is_primary.cmp(&a.is_primary))
            .then_with(|| a.interface_name.cmp(&b.interface_name))
    });

    items.push(NetworkInterfaceIp {
        ip: "localhost".to_string(),
        interface_name: "Loopback".to_string(),
        is_primary: false,
        is_virtual: false,
        port_reachable: false,
    });

    items
}

pub(crate) fn parse_netstat_listening_for_port(
    netstat_out: &str,
    port: u16,
) -> (Vec<String>, bool) {
    let target_suffix = format!(":{}", port);
    let mut bind_addresses = Vec::new();
    let mut seen = HashSet::new();
    let mut bound_external = false;

    for line in netstat_out.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        if !cols[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        let is_listening = cols.iter().any(|c| c.eq_ignore_ascii_case("LISTENING"));
        if !is_listening {
            continue;
        }
        let local_addr = cols[1];
        if let Some(bind_ip) = local_addr.strip_suffix(&target_suffix) {
            let clean_ip = bind_ip.trim_matches(|c| c == '[' || c == ']').to_string();
            if seen.insert(clean_ip.to_lowercase()) {
                if clean_ip == "0.0.0.0"
                    || clean_ip == "::"
                    || (!clean_ip.starts_with("127.") && clean_ip != "::1")
                {
                    bound_external = true;
                }
                bind_addresses.push(clean_ip);
            }
        }
    }

    (bind_addresses, bound_external)
}

pub(crate) fn parse_portproxy_output(out: &str) -> Vec<PortForwardRule> {
    let mut rules = Vec::new();
    for line in out.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() == 4
            && cols[0].parse::<std::net::Ipv4Addr>().is_ok()
            && cols[1].parse::<u16>().is_ok()
            && cols[2].parse::<std::net::Ipv4Addr>().is_ok()
            && cols[3].parse::<u16>().is_ok()
        {
            rules.push(PortForwardRule {
                listen_address: cols[0].to_string(),
                listen_port: cols[1].to_string(),
                connect_address: cols[2].to_string(),
                connect_port: cols[3].to_string(),
                mode: "netsh (Admin)".to_string(),
            });
        }
    }
    rules
}

struct UserPortForwardEntry {
    listen_address: String,
    listen_port: u16,
    connect_address: String,
    connect_port: u16,
    stop_flag: Arc<AtomicBool>,
}

fn user_port_forwards() -> &'static Mutex<HashMap<String, UserPortForwardEntry>> {
    static MAP: OnceLock<Mutex<HashMap<String, UserPortForwardEntry>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn managed_firewall_rule_name(port: u16) -> String {
    format!("WebHelper-Tomcat-TCP-{}", port)
}

fn port_spec_matches_port(spec: &str, target_port: u16) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_lowercase();
    // Ignore wildcard "Any" / JP "\u{3059}\u{3079}\u{3066}" to avoid false positives from broad app rules.
    if low == "any" || trimmed == "\u{3059}\u{3079}\u{3066}" {
        return false;
    }
    for part in trimmed.split(',') {
        let p = part.trim();
        if let Ok(single) = p.parse::<u16>() {
            if single == target_port {
                return true;
            }
        } else if let Some((s_str, e_str)) = p.split_once('-') {
            if let (Ok(s), Ok(e)) = (s_str.trim().parse::<u16>(), e_str.trim().parse::<u16>()) {
                if s <= target_port && target_port <= e {
                    return true;
                }
            }
        }
    }
    false
}

/// Scan `netsh advfirewall firewall show rule name=all dir=in` output for an enabled Inbound
/// Allow TCP rule that explicitly includes `port` in its `LocalPort`.
pub(crate) fn parse_firewall_allow_rule_for_port(output: &str, port: u16) -> Option<String> {
    #[derive(Default)]
    struct RuleState {
        name: String,
        expect_wrapped_name: bool,
        enabled: bool,
        dir_ok: bool,
        dir_seen: bool,
        proto_ok: bool,
        port_ok: bool,
        action_allow: bool,
    }

    impl RuleState {
        fn is_match(&self) -> Option<String> {
            let dir_valid = !self.dir_seen || self.dir_ok;
            if !self.name.trim().is_empty()
                && self.enabled
                && dir_valid
                && self.proto_ok
                && self.port_ok
                && self.action_allow
            {
                Some(self.name.trim().to_string())
            } else {
                None
            }
        }
    }

    let mut cur: Option<RuleState> = None;

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            if let Some(ref r) = cur {
                if let Some(matched) = r.is_match() {
                    return Some(matched);
                }
            }
            cur = None;
            continue;
        }
        if line.chars().all(|c| c == '-') {
            continue;
        }

        if let Some((k_raw, v_raw)) = line.split_once(':') {
            let key = k_raw.trim();
            let key_low = key.to_lowercase();
            let val = v_raw.trim();
            let val_low = val.to_lowercase();

            if key_low == "rule name" || key == "\u{898F}\u{5247}\u{540D}" {
                if let Some(ref r) = cur {
                    if let Some(matched) = r.is_match() {
                        return Some(matched);
                    }
                }
                let mut next = RuleState::default();
                if val.is_empty() {
                    next.expect_wrapped_name = true;
                } else {
                    next.name = val.to_string();
                }
                cur = Some(next);
                continue;
            }

            if let Some(ref mut r) = cur {
                if r.expect_wrapped_name && r.name.is_empty() {
                    r.name = line.to_string();
                    r.expect_wrapped_name = false;
                }
                if key_low == "enabled" || key == "\u{6709}\u{52B9}" {
                    r.enabled = val_low == "yes" || val == "\u{306F}\u{3044}";
                } else if key_low == "direction" || key == "\u{65B9}\u{5411}" {
                    r.dir_seen = true;
                    r.dir_ok = val_low == "in" || val == "\u{53D7}\u{4FE1}";
                } else if key_low == "protocol" || key == "\u{30D7}\u{30ED}\u{30C8}\u{30B3}\u{30EB}"
                {
                    r.proto_ok = val_low == "tcp" || val_low == "6";
                } else if key_low == "localport"
                    || key == "\u{30ED}\u{30FC}\u{30AB}\u{30EB} \u{30DD}\u{30FC}\u{30C8}"
                    || key == "\u{30ED}\u{30FC}\u{30AB}\u{30EB}\u{30DD}\u{30FC}\u{30C8}"
                {
                    r.port_ok = port_spec_matches_port(val, port);
                } else if key_low == "action" || key == "\u{64CD}\u{4F5C}" {
                    r.action_allow = val_low == "allow" || val == "\u{8A31}\u{53EF}";
                }
            }
        } else if let Some(ref mut r) = cur {
            if r.expect_wrapped_name && r.name.is_empty() {
                r.name = line.to_string();
                r.expect_wrapped_name = false;
            }
        }
    }

    if let Some(ref r) = cur {
        if let Some(matched) = r.is_match() {
            return Some(matched);
        }
    }

    None
}

fn probe_tcp_port_open(ip: &str, port: u16) -> bool {
    let clean = ip.trim();
    if clean.is_empty() || port == 0 {
        return false;
    }
    let host = if clean.eq_ignore_ascii_case("localhost") {
        "127.0.0.1"
    } else {
        clean
    };
    let Ok(addr) = format!("{}:{}", host, port).parse::<std::net::SocketAddr>() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(180)).is_ok()
}

/// Inspect TCP listening bindings, Windows Firewall rule, and port forward rules for `port`.
pub fn inspect_port_network_status(port: u16) -> PortNetworkStatus {
    let mut bind_addresses = Vec::new();
    let mut bound_external = false;
    let mut firewall_rule_open = false;
    let mut managed_firewall_rule_open = false;
    let mut firewall_detail = format!("No inbound allow rule detected for TCP port {}", port);
    let mut port_forwards = Vec::new();

    if let Ok(guard) = user_port_forwards().lock() {
        for entry in guard.values() {
            if !entry.stop_flag.load(Ordering::Relaxed) {
                port_forwards.push(PortForwardRule {
                    listen_address: entry.listen_address.clone(),
                    listen_port: entry.listen_port.to_string(),
                    connect_address: entry.connect_address.clone(),
                    connect_port: entry.connect_port.to_string(),
                    mode: "UserProxy (No Admin)".to_string(),
                });
            }
        }
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        if let Ok(out) = Command::new("netstat")
            .args(["-ano", "-p", "tcp"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let txt = decode_windows_cmd_bytes(&out.stdout);
            let (addrs, ext) = parse_netstat_listening_for_port(&txt, port);
            bind_addresses = addrs;
            bound_external = ext;
        }

        let rule_name = managed_firewall_rule_name(port);
        if let Ok(out) = Command::new("netsh")
            .args([
                "advfirewall",
                "firewall",
                "show",
                "rule",
                &format!("name={}", rule_name),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let txt = decode_windows_cmd_bytes(&out.stdout);
            let low = txt.to_lowercase();
            if out.status.success() && low.contains(&rule_name.to_lowercase()) {
                let enabled_yes = (low.contains("enabled:") && low.contains("yes"))
                    || (txt.contains("\u{6709}\u{52B9}:") && txt.contains("\u{306F}\u{3044}"));
                let action_allow = (low.contains("action:") && low.contains("allow"))
                    || (txt.contains("\u{64CD}\u{4F5C}:") && txt.contains("\u{8A31}\u{53EF}"));
                if enabled_yes && action_allow {
                    firewall_rule_open = true;
                    managed_firewall_rule_open = true;
                    firewall_detail =
                        format!("Firewall rule '{}' is OPEN (Allow TCP {})", rule_name, port);
                } else {
                    firewall_detail = format!(
                        "Firewall rule '{}' exists but is disabled/blocked",
                        rule_name
                    );
                }
            }
        }

        if !firewall_rule_open {
            if let Ok(out) = Command::new("netsh")
                .args(["advfirewall", "firewall", "show", "rule", "name=all", "dir=in"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                if out.status.success() {
                    let txt = decode_windows_cmd_bytes(&out.stdout);
                    if let Some(existing_rule) = parse_firewall_allow_rule_for_port(&txt, port) {
                        firewall_rule_open = true;
                        firewall_detail = format!(
                            "Existing Firewall rule '{}' allows TCP port {}",
                            existing_rule, port
                        );
                    }
                }
            }
        }

        if let Ok(out) = Command::new("netsh")
            .args(["interface", "portproxy", "show", "v4tov4"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let txt = decode_windows_cmd_bytes(&out.stdout);
            port_forwards.extend(parse_portproxy_output(&txt));
        }
    }

    let is_listening = !bind_addresses.is_empty();
    let listening_detail = if !is_listening {
        format!("Port {} is not listening (Tomcat stopped)", port)
    } else if bound_external {
        format!(
            "Listening on {} (External LAN/VPN accessible)",
            bind_addresses.join(", ")
        )
    } else {
        format!(
            "Listening on {} ONLY (Localhost only - use Port Forward or Public IP)",
            bind_addresses.join(", ")
        )
    };

    PortNetworkStatus {
        port,
        is_listening,
        bind_addresses,
        bound_external,
        listening_detail,
        firewall_rule_open,
        managed_firewall_rule_open,
        firewall_detail,
        open_external_ips: Vec::new(),
        port_forwards,
    }
}

#[cfg(windows)]
fn run_elevated_cmd_steps(steps: &[(String, bool)]) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    static BATCH_SEQ: AtomicU64 = AtomicU64::new(1);

    let seq = BATCH_SEQ.fetch_add(1, Ordering::Relaxed);
    let batch_path = std::env::temp_dir().join(format!(
        "webhelper_uac_{}_{}.cmd",
        std::process::id(),
        seq
    ));

    let mut lines = Vec::with_capacity(steps.len() * 2 + 2);
    lines.push("@echo off".to_string());
    lines.push("chcp 65001 >nul".to_string());
    for (cmd, must_succeed) in steps {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            continue;
        }
        if *must_succeed {
            lines.push(trimmed.to_string());
            lines.push("if errorlevel 1 exit /b %errorlevel%".to_string());
        } else {
            lines.push(format!("{} >nul 2>&1", trimmed));
        }
    }
    let content = format!("{}\r\n", lines.join("\r\n"));
    fs::write(&batch_path, content.as_bytes())
        .map_err(|e| format!("Failed to write temporary elevated batch script: {}", e))?;

    let ps_batch = batch_path.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $p = Start-Process -FilePath 'cmd.exe' -ArgumentList '/C \"{}\"' -Verb RunAs -Wait -WindowStyle Hidden -PassThru; if ($null -eq $p) {{ exit 1 }}; exit $p.ExitCode",
        ps_batch
    );

    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    let _ = fs::remove_file(&batch_path);

    let out = out.map_err(|e| format!("Failed to invoke elevated command: {}", e))?;

    if !out.status.success() {
        let err = decode_windows_cmd_bytes(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Administrator permission (UAC) was cancelled or elevated command failed.".to_string()
        } else {
            err
        });
    }
    Ok(())
}

/// Open an inbound TCP port in Windows Defender Firewall (requests UAC elevation).
pub fn open_firewall_port(port: u16) -> Result<String, String> {
    if port == 0 {
        return Err("Port must be between 1 and 65535.".to_string());
    }
    #[cfg(windows)]
    {
        let rule_name = managed_firewall_rule_name(port);
        let steps = vec![
            (
                format!("netsh advfirewall firewall delete rule name=\"{}\"", rule_name),
                false,
            ),
            (
                format!(
                    "netsh advfirewall firewall add rule name=\"{}\" dir=in action=allow protocol=TCP localport={} profile=any",
                    rule_name, port
                ),
                true,
            ),
        ];
        run_elevated_cmd_steps(&steps)?;
        let st = inspect_port_network_status(port);
        if st.firewall_rule_open {
            Ok(format!(
                "Opened Windows Firewall inbound TCP port {} ({}).",
                port, rule_name
            ))
        } else {
            Err(format!(
                "Command completed but firewall rule '{}' was not detected.",
                rule_name
            ))
        }
    }
    #[cfg(not(windows))]
    {
        Err("Windows Firewall management is only supported on Windows.".to_string())
    }
}

/// Remove the managed Windows Defender Firewall rule for `port`.
pub fn close_firewall_port(port: u16) -> Result<String, String> {
    if port == 0 {
        return Err("Port must be between 1 and 65535.".to_string());
    }
    #[cfg(windows)]
    {
        let rule_name = managed_firewall_rule_name(port);
        let steps = vec![(
            format!("netsh advfirewall firewall delete rule name=\"{}\"", rule_name),
            true,
        )];
        run_elevated_cmd_steps(&steps)?;
        Ok(format!(
            "Closed Windows Firewall rule '{}' (TCP {}).",
            rule_name, port
        ))
    }
    #[cfg(not(windows))]
    {
        Err("Windows Firewall management is only supported on Windows.".to_string())
    }
}

/// Forward TCP traffic either via persistent Windows `netsh interface portproxy` (Admin/UAC, optionally opening Firewall)
/// or in user-space (`UserProxy`, No Admin).
pub fn add_port_forward(
    listen_port: u16,
    connect_address: &str,
    connect_port: u16,
    mode: Option<&str>,
    open_firewall: bool,
) -> Result<String, String> {
    if listen_port == 0 || connect_port == 0 {
        return Err("Ports must be between 1 and 65535.".to_string());
    }
    let trimmed = connect_address.trim();
    let clean_target = if trimmed.eq_ignore_ascii_case("localhost") {
        "127.0.0.1".to_string()
    } else if trimmed.parse::<std::net::Ipv4Addr>().is_ok() {
        trimmed.to_string()
    } else {
        return Err(format!(
            "Invalid target IPv4 address '{}'. Enter a valid IPv4 (e.g. 127.0.0.1).",
            trimmed
        ));
    };

    let use_netsh = !mode
        .map(str::trim)
        .map(|m| m.eq_ignore_ascii_case("user_proxy") || m.eq_ignore_ascii_case("userproxy"))
        .unwrap_or(false);

    if use_netsh {
        #[cfg(windows)]
        {
            let mut steps = vec![
                (
                    format!(
                        "netsh interface portproxy delete v4tov4 listenaddress=0.0.0.0 listenport={}",
                        listen_port
                    ),
                    false,
                ),
                (
                    format!(
                        "netsh interface portproxy add v4tov4 listenaddress=0.0.0.0 listenport={} connectaddress={} connectport={}",
                        listen_port, clean_target, connect_port
                    ),
                    true,
                ),
            ];
            let rule_name = managed_firewall_rule_name(listen_port);
            if open_firewall {
                steps.push((
                    format!("netsh advfirewall firewall delete rule name=\"{}\"", rule_name),
                    false,
                ));
                steps.push((
                    format!(
                        "netsh advfirewall firewall add rule name=\"{}\" dir=in action=allow protocol=TCP localport={} profile=any",
                        rule_name, listen_port
                    ),
                    true,
                ));
            }
            run_elevated_cmd_steps(&steps)?;

            let st = inspect_port_network_status(listen_port);
            let verified = st.port_forwards.iter().any(|r| {
                r.listen_address == "0.0.0.0"
                    && r.listen_port == listen_port.to_string()
                    && r.connect_address == clean_target
                    && r.connect_port == connect_port.to_string()
            });
            if !verified {
                return Err(format!(
                    "netsh portproxy completed but rule 0.0.0.0:{} -> {}:{} was not found (ensure IP Helper / iphlpsvc service is running).",
                    listen_port, clean_target, connect_port
                ));
            }
            let fw_note = if open_firewall {
                if st.firewall_rule_open {
                    format!(" + Windows Firewall TCP {} OPEN", listen_port)
                } else {
                    format!(" (Check Firewall TCP {})", listen_port)
                }
            } else {
                String::new()
            };
            return Ok(format!(
                "Port Forward active (netsh Admin): 0.0.0.0:{} -> {}:{}{}",
                listen_port, clean_target, connect_port, fw_note
            ));
        }
        #[cfg(not(windows))]
        {
            return Err("netsh portproxy is only supported on Windows.".to_string());
        }
    }

    // Stop any existing user-space forwarder on the same listen_port first
    if let Ok(mut guard) = user_port_forwards().lock() {
        let keys_to_remove: Vec<String> = guard
            .iter()
            .filter(|(_, v)| v.listen_port == listen_port)
            .map(|(k, _)| k.clone())
            .collect();
        for k in keys_to_remove {
            if let Some(old) = guard.remove(&k) {
                old.stop_flag.store(true, Ordering::SeqCst);
                let wake_ip = if old.listen_address == "0.0.0.0" {
                    "127.0.0.1".to_string()
                } else {
                    old.listen_address.clone()
                };
                if let Ok(sock) = format!("{}:{}", wake_ip, old.listen_port).parse() {
                    let _ = TcpStream::connect_timeout(&sock, Duration::from_millis(80));
                }
            }
        }
    }

    let mut chosen_listen_addr = "0.0.0.0".to_string();
    let listener = match TcpListener::bind(format!("0.0.0.0:{}", listen_port)) {
        Ok(l) => l,
        Err(first_err) => {
            if let Ok(lan_ip) = detect_local_machine_ip() {
                if !lan_ip.is_empty() && lan_ip != "127.0.0.1" && lan_ip != "localhost" {
                    match TcpListener::bind(format!("{}:{}", lan_ip, listen_port)) {
                        Ok(l) => {
                            chosen_listen_addr = lan_ip;
                            l
                        }
                        Err(second_err) => {
                            return Err(format!(
                                "Cannot bind port {} on 0.0.0.0 ({}) or {} ({}). Try a different Listen Port (e.g. 8081).",
                                listen_port, first_err, lan_ip, second_err
                            ));
                        }
                    }
                } else {
                    return Err(format!(
                        "Cannot bind 0.0.0.0:{} ({}). Try a different Listen Port (e.g. 8081).",
                        listen_port, first_err
                    ));
                }
            } else {
                return Err(format!(
                    "Cannot bind 0.0.0.0:{} ({}). Try a different Listen Port (e.g. 8081).",
                    listen_port, first_err
                ));
            }
        }
    };

    let key = format!("{}:{}", chosen_listen_addr, listen_port);
    let stop_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = user_port_forwards().lock() {
        guard.insert(
            key.clone(),
            UserPortForwardEntry {
                listen_address: chosen_listen_addr.clone(),
                listen_port,
                connect_address: clean_target.clone(),
                connect_port,
                stop_flag: Arc::clone(&stop_flag),
            },
        );
    }

    let target_addr = format!("{}:{}", clean_target, connect_port);
    std::thread::spawn(move || {
        for stream_res in listener.incoming() {
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            if let Ok(mut inbound) = stream_res {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                let tgt = target_addr.clone();
                std::thread::spawn(move || {
                    if let Ok(mut outbound) = TcpStream::connect(&tgt) {
                        let (Ok(mut in_r), Ok(mut out_r)) =
                            (inbound.try_clone(), outbound.try_clone())
                        else {
                            return;
                        };
                        let t1 = std::thread::spawn(move || {
                            let _ = io::copy(&mut in_r, &mut outbound);
                        });
                        let _ = io::copy(&mut out_r, &mut inbound);
                        let _ = t1.join();
                    }
                });
            }
        }
    });

    let st = inspect_port_network_status(listen_port);
    let fw_hint = if !st.firewall_rule_open {
        format!(
            " (Note: Firewall TCP {} is CLOSED - click 'Open Port {}' so external PCs can connect)",
            listen_port, listen_port
        )
    } else {
        String::new()
    };

    Ok(format!(
        "Port Forward active (No Admin): {}:{} -> {}:{}{}",
        chosen_listen_addr, listen_port, clean_target, connect_port, fw_hint
    ))
}

/// Remove a user-space or `netsh interface portproxy` rule.
pub fn remove_port_forward(listen_address: &str, listen_port: u16) -> Result<String, String> {
    if listen_port == 0 {
        return Err("Invalid listen port.".to_string());
    }
    let clean_addr = listen_address.trim();
    if clean_addr.parse::<std::net::Ipv4Addr>().is_err() {
        return Err(format!("Invalid listen IPv4 address '{}'.", clean_addr));
    }

    let key = format!("{}:{}", clean_addr, listen_port);
    if let Ok(mut guard) = user_port_forwards().lock() {
        if let Some(entry) = guard.remove(&key) {
            entry.stop_flag.store(true, Ordering::SeqCst);
            let wake_ip = if clean_addr == "0.0.0.0" {
                "127.0.0.1"
            } else {
                clean_addr
            };
            if let Ok(sock) = format!("{}:{}", wake_ip, listen_port).parse() {
                let _ = TcpStream::connect_timeout(&sock, Duration::from_millis(80));
            }
            return Ok(format!(
                "Stopped user-space port forward {}:{}",
                clean_addr, listen_port
            ));
        }
    }

    #[cfg(windows)]
    {
        let steps = vec![(
            format!(
                "netsh interface portproxy delete v4tov4 listenaddress={} listenport={}",
                clean_addr, listen_port
            ),
            true,
        )];
        run_elevated_cmd_steps(&steps)?;
        Ok(format!(
            "Removed netsh port forward rule {}:{}",
            clean_addr, listen_port
        ))
    }
    #[cfg(not(windows))]
    {
        Err("Port forwarding via netsh is only supported on Windows.".to_string())
    }
}

/// Build an Old -> New preview for applying the machine IP (or custom host/IP) to Tomcat & SSO,
/// including active machine interfaces and Windows port/firewall/portproxy status.
#[cfg_attr(not(test), allow(dead_code))]
pub fn preview_public_ip(
    project_path: Option<&str>,
    tomcat_path: Option<&str>,
) -> Result<PublicIpPreview, String> {
    preview_public_ip_for_port(project_path, tomcat_path, None)
}

/// Build an Old -> New preview and actively probe each machine interface IP on `check_port`
/// (defaults to Tomcat's configured HTTP port).
pub fn preview_public_ip_for_port(
    project_path: Option<&str>,
    tomcat_path: Option<&str>,
    check_port: Option<u16>,
) -> Result<PublicIpPreview, String> {
    let mut interfaces = list_network_interface_ips();
    let available_ips: Vec<String> = interfaces.iter().map(|i| i.ip.clone()).collect();
    let detected_ip = interfaces
        .iter()
        .find(|i| !i.is_virtual && i.ip != "localhost")
        .map(|i| i.ip.clone())
        .or_else(|| detect_local_machine_ip().ok())
        .ok_or_else(|| "Could not detect an active IPv4 address on this machine.".to_string())?;

    let tc_insp = inspect_tomcat_config(tomcat_path, project_path);

    let http_port = tc_insp
        .http_port
        .clone()
        .unwrap_or_else(|| "8080".to_string());
    let http_port_u16 = http_port.parse::<u16>().unwrap_or(8080);
    let target_port = check_port.filter(|&p| p > 0).unwrap_or(http_port_u16);
    let mut port_status = inspect_port_network_status(target_port);

    let mut open_external_ips = Vec::new();
    for iface in &mut interfaces {
        let reachable = probe_tcp_port_open(&iface.ip, target_port);
        iface.port_reachable = reachable;
        if reachable && iface.ip != "localhost" && !iface.ip.starts_with("127.") {
            open_external_ips.push(iface.ip.clone());
        }
    }
    port_status.open_external_ips = open_external_ips;

    let http_scheme = tc_insp
        .connectors
        .iter()
        .find(|c| !c.protocol.to_lowercase().contains("ajp"))
        .map(|c| c.scheme.clone())
        .unwrap_or_else(|| "http".to_string());

    let tomcat_old_host = tc_insp.host_name.clone();
    let tomcat_old_url = tc_insp
        .configured_url
        .clone()
        .unwrap_or_else(|| format_connector_url(&http_scheme, &tomcat_old_host, &http_port));
    let tomcat_new_url = format_connector_url(&http_scheme, &detected_ip, &http_port);

    let sso_file = project_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(canonicalize_project_display_path)
        .and_then(|p| {
            let bp = Path::new(&p);
            if bp.is_dir() {
                find_sso_client_properties_file(bp)
                    .map(|f| format_display_windows_path(&f))
            } else {
                None
            }
        });

    let sso_old_ip = tc_insp
        .sso_portal_domain
        .as_deref()
        .and_then(extract_host_or_ip);

    Ok(PublicIpPreview {
        detected_ip,
        available_ips,
        interfaces,
        port_status,
        tomcat_found: tc_insp.valid_tomcat_dir,
        tomcat_server_xml: tc_insp.server_xml_path,
        tomcat_old_host,
        tomcat_old_url,
        tomcat_new_url: tomcat_new_url.clone(),
        http_scheme,
        http_port,
        sso_found: tc_insp.sso_properties_found,
        sso_file,
        sso_old_domain: tc_insp.sso_portal_domain,
        sso_old_ip,
        sso_new_domain: tomcat_new_url,
    })
}

/// Detect local machine IPv4 (or use explicit `target_ip`) and apply it to Tomcat (`server.xml`, `Catalina/<ip>`)
/// and project IP-based URL configuration (`ssoclient.properties`).
pub fn apply_public_ip(
    project_path: Option<&str>,
    tomcat_path: Option<&str>,
    target_ip: Option<&str>,
) -> Result<PublicIpResult, String> {
    let ip = match target_ip.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => custom.to_string(),
        None => detect_local_machine_ip()?,
    };
    apply_public_ip_with_value(&ip, project_path, tomcat_path)
}

pub(crate) fn apply_public_ip_with_value(
    ip: &str,
    project_path: Option<&str>,
    tomcat_path: Option<&str>,
) -> Result<PublicIpResult, String> {
    let mut updated_files = Vec::new();
    let mut changes = Vec::new();

    let resolved_tc = tomcat_path
        .map(|s| s.trim().trim_matches('"').replace('\\', "/"))
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| detect_local_tomcat(project_path.unwrap_or("")));

    let mut old_host = "localhost".to_string();
    let mut http_port = "8080".to_string();
    let mut http_scheme = "http".to_string();

    if let Some(ref tc_str) = resolved_tc {
        let tc_insp = inspect_tomcat_config(Some(tc_str), project_path);
        if tc_insp.valid_tomcat_dir {
            old_host = tc_insp.host_name.clone();
            if let Some(ref p) = tc_insp.http_port {
                http_port = p.clone();
            }
            if let Some(c) = tc_insp
                .connectors
                .iter()
                .find(|c| !c.protocol.to_lowercase().contains("ajp"))
            {
                http_scheme = c.scheme.clone();
            }

            if let Some(ref sx_path) = tc_insp.server_xml_path {
                let sx_pb = Path::new(sx_path);
                let bytes =
                    fs::read(sx_pb).map_err(|e| format!("Failed to read server.xml: {}", e))?;
                let (raw, det_enc) = detect_and_decode_text(&bytes);
                let target_enc = detect_xml_declared_encoding(&raw, det_enc);
                let (new_xml, changed) = rewrite_server_xml_host_and_address(&raw, ip);
                if changed {
                    let encoded = encode_text(&new_xml, target_enc)
                        .or_else(|_| encode_text(&new_xml, TextEncoding::Utf8))
                        .map_err(|e| format!("Failed to encode server.xml: {}", e))?;
                    fs::write(sx_pb, encoded)
                        .map_err(|e| format!("Failed to write server.xml: {}", e))?;
                    updated_files.push("server.xml".to_string());
                    changes.push(format!("Tomcat server.xml Host -> {}", ip));
                }
            }

            if !old_host.eq_ignore_ascii_case(ip) {
                let tc_dir = PathBuf::from(tc_str.replace('/', "\\"));
                let old_cat_dir = tc_dir.join("conf").join("Catalina").join(&old_host);
                let new_cat_dir = tc_dir.join("conf").join("Catalina").join(ip);
                if old_cat_dir.is_dir() {
                    let _ = fs::create_dir_all(&new_cat_dir);
                    if let Ok(rd) = fs::read_dir(&old_cat_dir) {
                        let mut copied = 0usize;
                        for entry in rd.filter_map(|e| e.ok()) {
                            let src = entry.path();
                            if src.is_file()
                                && src
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| e.eq_ignore_ascii_case("xml"))
                                    .unwrap_or(false)
                            {
                                let dst = new_cat_dir.join(entry.file_name());
                                if !dst.exists() && fs::copy(&src, &dst).is_ok() {
                                    copied += 1;
                                }
                            }
                        }
                        if copied > 0 {
                            changes.push(format!(
                                "Copied {} context XML(s) to conf/Catalina/{}/",
                                copied, ip
                            ));
                        }
                    }
                }
            }
        }
    }

    let target_url = format_connector_url(&http_scheme, ip, &http_port);

    if let Some(proj_raw) = project_path.map(str::trim).filter(|s| !s.is_empty()) {
        let proj_disp = canonicalize_project_display_path(proj_raw);
        let base_proj = Path::new(&proj_disp);
        if base_proj.is_dir() {
            if let Some(sso_pb) = find_sso_client_properties_file(base_proj) {
                let bytes = fs::read(&sso_pb)
                    .map_err(|e| format!("Failed to read ssoclient.properties: {}", e))?;
                let (content, orig_enc) = detect_and_decode_text(&bytes);
                let line_ending = if content.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                let trailing_nl = content.ends_with('\n');
                let mut out_lines = Vec::new();
                let mut changed = false;
                let mut saw_domain = false;

                for raw_line in content.lines() {
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                        out_lines.push(raw_line.to_string());
                        continue;
                    }
                    if let Some(eq_idx) = raw_line.find('=') {
                        let key_raw = &raw_line[..eq_idx];
                        let key_lower = key_raw.trim().to_lowercase();
                        let val_raw = raw_line[eq_idx + 1..].trim();
                        if key_lower == "portaldomain" {
                            saw_domain = true;
                            if val_raw != target_url {
                                changed = true;
                                out_lines.push(format!(
                                    "{}={}",
                                    key_raw,
                                    escape_properties_value(&target_url)
                                ));
                                continue;
                            }
                        } else {
                            let (new_v, v_changed) = replace_url_host_preserving_port_and_path(
                                val_raw,
                                &[&old_host, "localhost", "127.0.0.1"],
                                ip,
                            );
                            if v_changed {
                                changed = true;
                                out_lines.push(format!("{}={}", key_raw, new_v));
                                continue;
                            }
                        }
                    }
                    out_lines.push(raw_line.to_string());
                }

                if !saw_domain {
                    changed = true;
                    out_lines.push(format!(
                        "PortalDomain={}",
                        escape_properties_value(&target_url)
                    ));
                }

                if changed {
                    let mut final_text = out_lines.join(line_ending);
                    if trailing_nl || !final_text.ends_with(line_ending) {
                        final_text.push_str(line_ending);
                    }
                    let encoded = encode_text(&final_text, orig_enc)
                        .or_else(|_| encode_text(&final_text, TextEncoding::Utf8))
                        .map_err(|e| format!("Failed to encode ssoclient.properties: {}", e))?;
                    fs::write(&sso_pb, encoded)
                        .map_err(|e| format!("Failed to write ssoclient.properties: {}", e))?;
                    updated_files.push("ssoclient.properties".to_string());
                    changes.push(format!(
                        "ssoclient.properties PortalDomain -> {}",
                        target_url
                    ));
                }
            }
        }
    }

    #[cfg(not(test))]
    let _ = crate::modules::settings::save_web_defaults(
        None,
        None,
        None,
        None,
        Some(&target_url),
        resolved_tc.as_deref(),
        None,
    );

    let message = if changes.is_empty() {
        format!("Public IP {} is already configured ({}).", ip, target_url)
    } else {
        format!(
            "Applied Public IP {} ({}):\n- {}",
            ip,
            target_url,
            changes.join("\n- ")
        )
    };

    Ok(PublicIpResult {
        ip: ip.to_string(),
        target_url,
        updated_files,
        changes,
        message,
    })
}


pub fn detect_tomcat_machine_ip() -> Result<String, String> {
    let interfaces = list_network_interface_ips();
    interfaces.iter().filter(|entry| entry.ip.starts_with("172."))
        .min_by_key(|entry| entry.is_virtual)
        .map(|entry| entry.ip.clone()).map(Ok)
        .unwrap_or_else(detect_local_machine_ip)
}

pub fn save_tomcat_url(tomcat_path: &str, project_path: Option<&str>, target_url: &str) -> Result<String, String> {
    let url = tauri::Url::parse(target_url.trim()).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some()
        || url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err("Enter a Tomcat base URL such as http://172.16.0.196:8085".to_string());
    }
    let host = url.host_str().ok_or("URL is missing a host")?;
    if !host.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-') {
        return Err("Use an IPv4 address or hostname for Tomcat.".to_string());
    }
    let port = url.port_or_known_default().filter(|port| *port > 0).ok_or("Invalid URL port")?.to_string();
    let info = inspect_tomcat_config(Some(tomcat_path), project_path);
    let old_url = info.configured_url.as_deref().ok_or("Tomcat has no HTTP connector")?;
    if tauri::Url::parse(old_url).map_err(|e| e.to_string())?.scheme() != url.scheme() {
        return Err("Keep the connector's existing HTTP/HTTPS scheme when editing this URL.".to_string());
    }
    let target = url.as_str().trim_end_matches('/').to_string();
    let server_path = PathBuf::from(info.server_xml_path.as_ref().ok_or("server.xml not found")?);
    let bytes = fs::read(&server_path).map_err(|e| e.to_string())?;
    let (raw, encoding) = detect_and_decode_text(&bytes);
    let (mut updated, _) = rewrite_server_xml_host_and_address(&raw, host);
    let mut cursor = 0;
    while let Some(relative) = updated[cursor..].find('<') {
        let start = cursor + relative;
        if updated[start..].starts_with("<!--") {
            cursor = updated[start..].find("-->").map(|end| start + end + 3).unwrap_or(updated.len());
            continue;
        }
        let Some(end) = updated[start..].find('>').map(|end| start + end + 1) else { break; };
        let tag = &updated[start..end];
        if tag.to_lowercase().starts_with("<connector") && extract_xml_attr(tag, "port") == info.http_port {
            let (replacement, _) = replace_xml_attr_in_tag(tag, "port", &port);
            updated.replace_range(start..end, &replacement);
            break;
        }
        cursor = end;
    }
    let encoded = encode_text(&updated, detect_xml_declared_encoding(&raw, encoding))?;
    let mut planned: Vec<(PathBuf, Option<Vec<u8>>, Vec<u8>)> = vec![(server_path, Some(bytes), encoded)];
    // Carry existing deployments to the renamed Tomcat virtual host.
    let root = Path::new(tomcat_path).join("conf").join("Catalina");
    if !info.host_name.eq_ignore_ascii_case(host) && root.join(&info.host_name).is_dir() {
        for entry in fs::read_dir(root.join(&info.host_name)).map_err(|e| e.to_string())? {
            let source = entry.map_err(|e| e.to_string())?.path();
            if source.extension().and_then(|value| value.to_str()) != Some("xml") { continue; }
            let destination = root.join(host).join(source.file_name().ok_or("Invalid context file")?);
            if !destination.exists() {
                planned.push((destination, None, fs::read(&source).map_err(|e| e.to_string())?));
            }
        }
    }
    if let Some(project) = project_path {
        let base = Path::new(project);
        let inspection = crate::modules::web_config::inspect_web_project(project);
        let mut files: Vec<PathBuf> = find_sso_client_properties_file(base).into_iter().collect();
        files.extend(inspection.portal_files.iter().filter_map(|file| file.path.as_ref()).map(PathBuf::from)
            .filter(|path| path.file_name().and_then(|name| name.to_str()) != Some(".project")));
        for path in files {
            let original = fs::read(&path).map_err(|e| e.to_string())?;
            let (text, encoding) = detect_and_decode_text(&original);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let new_text = if name.eq_ignore_ascii_case("ssoclient.properties") || name.eq_ignore_ascii_case("ssoclien.properties") {
                let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
                let mut found = false;
                let mut lines = Vec::new();
                for line in text.lines() {
                    if let Some((key, separator, _)) = split_property_key_value(line) {
                        if key.trim().eq_ignore_ascii_case("portaldomain") {
                            found = true;
                            lines.push(format!("{}{}{}", key, separator, if separator == ',' { target.clone() } else { escape_properties_value(&target) }));
                            continue;
                        }
                    }
                    lines.push(line.to_string());
                }
                if !found { lines.push(format!("PortalDomain={}", escape_properties_value(&target))); }
                let mut result = lines.join(ending);
                if text.ends_with('\n') { result.push_str(ending); }
                result
            } else { crate::modules::web_config::configure_portal_text(&path, &text, &target) };
            planned.push((path, Some(original), encode_text(&new_text, encoding)?));
        }
    }
    let mut written = Vec::new();
    let save_result = (|| -> Result<(), String> {
        for (index, (path, previous, next)) in planned.iter().enumerate() {
            if previous.as_ref() == Some(next) { continue; }
            if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            written.push(index);
            fs::write(path, next).map_err(|e| format!("{}: {}", path.display(), e))?;
        }
        crate::modules::settings::save_web_defaults(None, None, None, None, Some(&target), Some(tomcat_path), None)?;
        Ok(())
    })();
    if let Err(error) = save_result {
        let mut rollback_errors = Vec::new();
        for index in written.into_iter().rev() {
            let (path, previous, _) = &planned[index];
            let result = match previous { Some(bytes) => fs::write(path, bytes), None => fs::remove_file(path) };
            if let Err(failure) = result { rollback_errors.push(format!("{}: {}", path.display(), failure)); }
        }
        return Err(format!("Save failed: {}. Rollback errors: {}", error, rollback_errors.join(", ")));
    }
    Ok(format!("Saved {} and synchronized project IP configuration. Restart Tomcat to use the updated server configuration.", target))
}
