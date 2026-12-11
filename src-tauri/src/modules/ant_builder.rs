use crate::modules::encoding::{detect_and_decode_text, encode_text};
use crate::modules::tomcat_manager::ensure_tomcat_context_for_project;
use crate::modules::web_config::detect_java_env;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntEnvInfo {
    pub available: bool,
    pub version: Option<String>,
    pub short_label: String,
    pub ant_home: Option<String>,
    pub ant_exe: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAntScanResult {
    pub project_path: String,
    pub is_valid_directory: bool,
    pub build_folder_found: bool,
    pub build_folder_path: Option<String>,
    pub build_xml_found: bool,
    pub build_xml_path: Option<String>,
    pub filter_folder_found: bool,
    pub filter_folder_path: Option<String>,
    pub filter_files: Vec<String>,
    pub project_name: Option<String>,
    pub default_target: Option<String>,
    pub ant_targets: Vec<String>,
    pub ant_available: bool,
    pub ant_version: Option<String>,
    pub summary_messages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAntAutoConfigResult {
    pub success: bool,
    pub properties_file: Option<String>,
    pub changes: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAntBuildResult {
    pub success: bool,
    pub cancelled: bool,
    pub exit_code: Option<i32>,
    pub message: String,
    pub build_dir: String,
    pub target: String,
    pub properties_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAntBuildLogEvent {
    pub tab_id: String,
    pub line: String,
}

struct ActiveBuildEntry {
    pid: u32,
    cancelled: bool,
}

fn active_builds() -> &'static Mutex<HashMap<String, ActiveBuildEntry>> {
    static MAP: OnceLock<Mutex<HashMap<String, ActiveBuildEntry>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(windows)]
fn kill_process_tree(pid: u32) {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

pub fn cancel_web_ant_build(tab_id: &str) -> Result<bool, String> {
    let mut guard = active_builds()
        .lock()
        .map_err(|_| "Failed to lock active build state.".to_string())?;
    if let Some(entry) = guard.get_mut(tab_id) {
        entry.cancelled = true;
        #[cfg(windows)]
        kill_process_tree(entry.pid);
        return Ok(true);
    }
    Ok(false)
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let pattern = format!("{}={}", attr, quote);
        if let Some(start_idx) = tag.find(&pattern) {
            let val_start = start_idx + pattern.len();
            if let Some(end_idx) = tag[val_start..].find(quote) {
                return Some(tag[val_start..val_start + end_idx].to_string());
            }
        }
    }
    None
}

pub fn parse_build_xml(content: &str) -> (Option<String>, Option<String>, Vec<String>) {
    let mut project_name = None;
    let mut default_target = None;
    let mut targets = Vec::new();

    if let Some(proj_start) = content.find("<project") {
        if let Some(proj_end) = content[proj_start..].find('>') {
            let tag_content = &content[proj_start..proj_start + proj_end];
            project_name = extract_attr(tag_content, "name");
            default_target = extract_attr(tag_content, "default");
        }
    }

    let mut search_from = 0;
    while let Some(rel_start) = content[search_from..].find("<target") {
        let tag_start = search_from + rel_start;
        if let Some(rel_end) = content[tag_start..].find('>') {
            let tag_end = tag_start + rel_end;
            let tag_content = &content[tag_start..tag_end];
            if let Some(target_name) = extract_attr(tag_content, "name") {
                let trimmed = target_name.trim().to_string();
                if !trimmed.is_empty() && !targets.contains(&trimmed) {
                    targets.push(trimmed);
                }
            }
            search_from = tag_end + 1;
        } else {
            break;
        }
    }

    let has_packages = targets.iter().any(|t| t.contains("package") || t.contains("war"));
    if has_packages {
        targets.retain(|t| t != "compile" && t != "init" && t != "clean");
    }

    (project_name, default_target, targets)
}

pub fn find_build_dir(project_path: &str) -> Option<PathBuf> {
    let base = Path::new(project_path.trim().trim_matches('"'));
    let in_build = base.join("build").join("build.xml");
    if in_build.is_file() {
        return Some(base.join("build"));
    }
    let in_root = base.join("build.xml");
    if in_root.is_file() {
        return Some(base.to_path_buf());
    }
    None
}

pub fn find_properties_for_target(build_dir: &Path, target: &str) -> Option<PathBuf> {
    let build_xml_path = build_dir.join("build.xml");
    if let Ok(bytes) = fs::read(&build_xml_path) {
        let (content, _) = detect_and_decode_text(&bytes);
        let mut in_target = false;
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("<target")
                && (trimmed.contains(&format!("name=\"{}\"", target))
                    || trimmed.contains(&format!("name='{}'", target)))
            {
                in_target = true;
            } else if in_target && trimmed.starts_with("</target>") {
                break;
            }

            if in_target {
                if let Some(prop_file) = extract_attr(trimmed, "file") {
                    if prop_file.ends_with(".properties") {
                        let candidate = build_dir.join(&prop_file);
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
    }

    let prefix = target
        .strip_suffix("-package")
        .or_else(|| target.strip_suffix("-pkg"))
        .unwrap_or(target);

    let candidates = vec![
        format!("{}.properties", target),
        format!("{}.properties", prefix),
        format!("{}.properties", prefix.replace('-', "_")),
    ];

    let check_folders = vec![
        build_dir.join("filters"),
        build_dir.join("filter"),
        build_dir.to_path_buf(),
        build_dir
            .parent()
            .map(|p| p.join("build").join("filters"))
            .unwrap_or_default(),
        build_dir
            .parent()
            .map(|p| p.join("build").join("filter"))
            .unwrap_or_default(),
        build_dir
            .parent()
            .map(|p| p.join("filters"))
            .unwrap_or_default(),
        build_dir
            .parent()
            .map(|p| p.join("filter"))
            .unwrap_or_default(),
    ];

    for folder in check_folders {
        if folder.is_dir() {
            for c in &candidates {
                let candidate_path = folder.join(c);
                if candidate_path.is_file() {
                    return Some(candidate_path);
                }
            }
        }
    }

    None
}

fn extract_short_ant_label(raw_version: Option<&str>) -> String {
    if let Some(raw) = raw_version {
        let lower = raw.to_lowercase();
        if let Some(idx) = lower.find("version ") {
            let after = &raw[idx + "version ".len()..];
            let ver = after.split_whitespace().next().unwrap_or("").trim();
            if !ver.is_empty() {
                return format!("Ant {}", ver);
            }
        }
        return raw.to_string();
    }
    "Available".to_string()
}

fn run_ant_version_cmd(cmd_target: &str) -> Option<String> {
    #[cfg(windows)]
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/c", cmd_target, "-version"]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let (decoded, _) = detect_and_decode_text(&out.stdout);
            return decoded
                .lines()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string());
        }
    }
    None
}

fn detect_system_ant_version() -> (bool, Option<String>) {
    if let Some(ver) = run_ant_version_cmd("ant") {
        return (true, Some(ver));
    }
    if let Ok(ant_home) = std::env::var("ANT_HOME") {
        let trimmed = ant_home.trim().trim_matches('"');
        if !trimmed.is_empty() {
            let ant_bat = Path::new(trimmed).join("bin").join("ant.bat");
            if ant_bat.is_file() {
                if let Some(ver) = run_ant_version_cmd(&ant_bat.to_string_lossy()) {
                    return (true, Some(ver));
                }
            }
        }
    }
    (false, None)
}

/// Detect local Apache Ant availability and version for the footer status bar.
pub fn detect_ant_env() -> AntEnvInfo {
    let ant_home = std::env::var("ANT_HOME")
        .ok()
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty());
    let mut ant_exe = {
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            let mut cmd = Command::new("where");
            cmd.arg("ant");
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.output().ok().and_then(|out| {
                if !out.status.success() {
                    return None;
                }
                let lines: Vec<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(|s| s.to_string())
                    .collect();
                lines
                    .iter()
                    .find(|l| l.to_lowercase().ends_with(".bat") || l.to_lowercase().ends_with(".cmd"))
                    .cloned()
                    .or_else(|| lines.into_iter().next())
            })
        }
        #[cfg(not(windows))]
        {
            None
        }
    };
    if ant_exe.is_none() {
        if let Some(ref ah) = ant_home {
            let bat = Path::new(ah).join("bin").join("ant.bat");
            if bat.is_file() {
                ant_exe = Some(bat.to_string_lossy().to_string());
            }
        }
    }
    let (available, version) = detect_system_ant_version();
    let short_label = if available {
        extract_short_ant_label(version.as_deref())
    } else {
        "Not found".to_string()
    };
    AntEnvInfo {
        available,
        version,
        short_label,
        ant_home,
        ant_exe,
    }
}

pub fn scan_web_ant_project(project_path: &str) -> WebAntScanResult {
    let clean_path = project_path.trim().trim_matches('"');
    let base_path = Path::new(clean_path);
    let (ant_available, ant_version) = detect_system_ant_version();

    if !base_path.is_dir() {
        return WebAntScanResult {
            project_path: clean_path.to_string(),
            is_valid_directory: false,
            build_folder_found: false,
            build_folder_path: None,
            build_xml_found: false,
            build_xml_path: None,
            filter_folder_found: false,
            filter_folder_path: None,
            filter_files: Vec::new(),
            project_name: None,
            default_target: None,
            ant_targets: Vec::new(),
            ant_available,
            ant_version,
            summary_messages: vec![format!("Invalid directory: {}", clean_path)],
        };
    }

    let mut summary = Vec::new();
    let build_candidate = base_path.join("build");
    let build_folder_found = build_candidate.is_dir();
    let build_folder_path = if build_folder_found {
        Some(build_candidate.to_string_lossy().replace('\\', "/"))
    } else {
        None
    };

    let build_dir_opt = find_build_dir(clean_path);
    let (build_xml_found, build_xml_path, project_name, default_target, ant_targets) =
        if let Some(ref b_dir) = build_dir_opt {
            let xml_pb = b_dir.join("build.xml");
            let xml_str = xml_pb.to_string_lossy().replace('\\', "/");
            if let Ok(bytes) = fs::read(&xml_pb) {
                let (content, _) = detect_and_decode_text(&bytes);
                let (p_name, d_tgt, tgts) = parse_build_xml(&content);
                summary.push(format!("Found build.xml at {}", xml_str));
                (true, Some(xml_str), p_name, d_tgt, tgts)
            } else {
                (true, Some(xml_str), None, None, Vec::new())
            }
        } else {
            summary.push("build.xml not found in build/ or project root.".to_string());
            (false, None, None, None, Vec::new())
        };

    let mut filter_folder_found = false;
    let mut filter_folder_path = None;
    let mut filter_files = Vec::new();
    let filter_candidates = [
        build_candidate.join("filter"),
        build_candidate.join("filters"),
        base_path.join("filter"),
        base_path.join("filters"),
    ];
    for fc in filter_candidates {
        if fc.is_dir() {
            filter_folder_found = true;
            filter_folder_path = Some(fc.to_string_lossy().replace('\\', "/"));
            if let Ok(entries) = fs::read_dir(&fc) {
                for entry in entries.flatten() {
                    if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                        filter_files.push(entry.file_name().to_string_lossy().to_string());
                    }
                }
            }
            filter_files.sort();
            break;
        }
    }

    WebAntScanResult {
        project_path: clean_path.to_string(),
        is_valid_directory: true,
        build_folder_found,
        build_folder_path,
        build_xml_found,
        build_xml_path,
        filter_folder_found,
        filter_folder_path,
        filter_files,
        project_name,
        default_target,
        ant_targets,
        ant_available,
        ant_version,
        summary_messages: summary,
    }
}

pub fn find_web_ant_target_properties(project_path: &str, target: &str) -> Option<String> {
    let build_dir = find_build_dir(project_path)?;
    let prop = find_properties_for_target(&build_dir, target)?;
    Some(prop.to_string_lossy().replace('\\', "/"))
}

pub fn run_web_ant_auto_config(
    project_path: &str,
    target: &str,
    tomcat_root: Option<&str>,
    context_path: Option<&str>,
) -> Result<WebAntAutoConfigResult, String> {
    let build_dir = find_build_dir(project_path).ok_or_else(|| {
        format!(
            "Cannot find build.xml in '{}' or its 'build' subfolder.",
            project_path
        )
    })?;

    let mut changes = Vec::new();
    let prop_path_opt = if !target.trim().is_empty() {
        find_properties_for_target(&build_dir, target)
    } else {
        None
    };

    if let Some(ref prop_pb) = prop_path_opt {
        if let Ok(bytes) = fs::read(prop_pb) {
            let (decoded, enc) = detect_and_decode_text(&bytes);
            let eol = if decoded.contains("\r\n") { "\r\n" } else { "\n" };
            let mut modified = false;
            let mut out_lines = Vec::new();
            let tc_norm = tomcat_root
                .map(|s| s.trim().replace('\\', "/"))
                .filter(|s| !s.is_empty());

            for line in decoded.lines() {
                let trimmed = line.trim();
                if let Some((k, _v)) = trimmed.split_once('=') {
                    let key_low = k.trim().to_lowercase();
                    if !trimmed.starts_with('#')
                        && (key_low == "tomcat.root"
                            || key_low == "tomcat.home"
                            || key_low == "catalina.home")
                    {
                        if let Some(ref tc) = tc_norm {
                            out_lines.push(format!("{}={}", k.trim(), tc));
                            modified = true;
                            continue;
                        }
                    }
                }
                out_lines.push(line.to_string());
            }

            if modified {
                let new_text = out_lines.join(eol) + eol;
                let out_bytes = encode_text(&new_text, enc)?;
                fs::write(prop_pb, out_bytes).map_err(|e| e.to_string())?;
                changes.push(format!(
                    "Updated {} with Tomcat path",
                    prop_pb.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
    }

    if let Some(tc) = tomcat_root.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(ctx_msg) = ensure_tomcat_context_for_project(tc, project_path, context_path) {
            changes.push(ctx_msg);
        }
    }

    let message = if changes.is_empty() {
        "Production Ant configuration verified (no changes needed).".to_string()
    } else {
        format!("Production Auto Config applied:\n- {}", changes.join("\n- "))
    };

    Ok(WebAntAutoConfigResult {
        success: true,
        properties_file: prop_path_opt.map(|p| p.to_string_lossy().replace('\\', "/")),
        changes,
        message,
    })
}

pub fn run_web_ant_build(
    app: AppHandle,
    tab_id: String,
    project_path: String,
    target: String,
) -> Result<WebAntBuildResult, String> {
    let build_dir = find_build_dir(&project_path).ok_or_else(|| {
        format!(
            "Cannot find build.xml in '{}' or its 'build' subfolder.",
            project_path
        )
    })?;
    let properties_file = find_properties_for_target(&build_dir, &target)
        .map(|p| p.to_string_lossy().replace('\\', "/"));

    let emit_line = |line: String| {
        let _ = app.emit(
            "ant-build-output",
            WebAntBuildLogEvent {
                tab_id: tab_id.clone(),
                line: line.clone(),
            },
        );
        let _ = app.emit("tomcat-cmd-log", line);
    };

    emit_line(format!(
        "[ANT BUILD] Running `ant {}` in {}...",
        target,
        build_dir.display()
    ));

    let java_info = detect_java_env(Some(&project_path));
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/c", "ant", &target])
        .current_dir(&build_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(ref jh) = java_info.java_home {
        cmd.env("JAVA_HOME", jh);
    }

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start Ant build: {}", e))?;
    let pid = child.id();

    if let Ok(mut guard) = active_builds().lock() {
        guard.insert(
            tab_id.clone(),
            ActiveBuildEntry {
                pid,
                cancelled: false,
            },
        );
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let spawn_reader = |stream: Box<dyn std::io::Read + Send>| {
        let app_c = app.clone();
        let tab_c = tab_id.clone();
        std::thread::spawn(move || {
            let mut br = BufReader::new(stream);
            let mut buf = Vec::with_capacity(512);
            loop {
                buf.clear();
                match br.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let (decoded, _) = detect_and_decode_text(&buf);
                        let clean = decoded.trim_end_matches(&['\r', '\n'][..]).to_string();
                        if !clean.is_empty() {
                            let _ = app_c.emit(
                                "ant-build-output",
                                WebAntBuildLogEvent {
                                    tab_id: tab_c.clone(),
                                    line: clean.clone(),
                                },
                            );
                            let _ = app_c.emit("tomcat-cmd-log", clean);
                        }
                    }
                }
            }
        })
    };

    let t_out = stdout.map(|s| spawn_reader(Box::new(s)));
    let t_err = stderr.map(|s| spawn_reader(Box::new(s)));

    let status = child.wait().map_err(|e| e.to_string())?;
    if let Some(t) = t_out {
        let _ = t.join();
    }
    if let Some(t) = t_err {
        let _ = t.join();
    }

    let was_cancelled = if let Ok(mut guard) = active_builds().lock() {
        guard
            .remove(&tab_id)
            .map(|e| e.cancelled)
            .unwrap_or(false)
    } else {
        false
    };

    let exit_code = status.code();
    let success = !was_cancelled && status.success();
    let message = if was_cancelled {
        format!("Ant build '{}' was cancelled.", target)
    } else if success {
        format!("Ant build '{}' succeeded (exit code 0).", target)
    } else {
        format!(
            "Ant build '{}' failed (exit code {:?}).",
            target, exit_code
        )
    };
    emit_line(format!("[ANT BUILD] {}", message));

    Ok(WebAntBuildResult {
        success,
        cancelled: was_cancelled,
        exit_code,
        message,
        build_dir: build_dir.to_string_lossy().replace('\\', "/"),
        target,
        properties_file,
    })
}
