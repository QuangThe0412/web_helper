mod modules;

use modules::db_manager::{DatabaseConfigInfo, DatabaseTestResult};
use modules::settings::{AppSettings, NormalizedProjectPath};
use modules::ant_builder::{AntEnvInfo, WebAntAutoConfigResult, WebAntBuildResult, WebAntScanResult};
use modules::tomcat_manager::{PublicIpPreview, PublicIpResult, TomcatCmdStatus, TomcatInspection};
use modules::web_config::{
    JavaEnvInfo, WebAutoConfigRequest, WebAutoConfigResult, WebProjectInspection,
};
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
pub struct LogFileReadResult {
    pub content: String,
    pub truncated: bool,
    pub total_bytes: u64,
}

#[tauri::command]
async fn get_settings() -> Result<AppSettings, String> {
    Ok(modules::settings::load_settings())
}

#[tauri::command]
async fn add_project_history(path: String) -> Result<AppSettings, String> {
    Ok(modules::settings::add_to_history(path))
}

#[tauri::command]
async fn remove_project_history(path: String) -> Result<AppSettings, String> {
    Ok(modules::settings::remove_from_history(path))
}

#[tauri::command]
async fn save_tabs_state(
    open_tabs: Vec<String>,
    active_tab_index: usize,
) -> Result<AppSettings, String> {
    modules::settings::save_open_tabs_state(open_tabs, active_tab_index)
}

#[tauri::command]
async fn normalize_project_path(path: String) -> Result<NormalizedProjectPath, String> {
    Ok(modules::settings::normalize_project_path(&path))
}

#[tauri::command]
async fn pick_folder() -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .pick_folder()
            .map(|p| modules::settings::format_display_windows_path(&p))
    })
    .await
    .map_err(|e| format!("Folder dialog error: {}", e))?;

    Ok(picked)
}

#[tauri::command]
async fn inspect_web_project(project_path: String) -> Result<WebProjectInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::web_config::inspect_web_project(&project_path)
    })
    .await
    .map_err(|e| format!("Inspect task error: {}", e))
}

#[tauri::command]
async fn run_web_auto_config(req: WebAutoConfigRequest) -> Result<WebAutoConfigResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::web_config::run_web_auto_config(req))
        .await
        .map_err(|e| format!("Auto config task error: {}", e))?
}

#[tauri::command]
async fn compile_portal_java_file(
    project_path: String,
    target_key: String,
    tomcat_root: Option<String>,
) -> Result<WebAutoConfigResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::web_config::compile_portal_java_file(&project_path, &target_key, tomcat_root.as_deref())
    })
    .await
    .map_err(|e| format!("Compile Java task error: {}", e))?
}

#[tauri::command]
async fn inspect_database_config(project_path: String) -> Result<DatabaseConfigInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::db_manager::inspect_database_config_web(&project_path)
    })
    .await
    .map_err(|e| format!("Inspect DB task error: {}", e))
}

#[tauri::command]
async fn test_database_connection(project_path: String) -> Result<DatabaseTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::db_manager::test_database_connection_web(&project_path)
    })
    .await
    .map_err(|e| format!("Test DB task error: {}", e))
}

#[tauri::command]
async fn read_text_file(path: String) -> Result<String, String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.is_file() {
        return Err(format!("File does not exist: {}", clean));
    }
    let meta = std::fs::metadata(p).map_err(|e| format!("Failed to stat file: {}", e))?;
    const MAX_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;
    if meta.len() > MAX_PREVIEW_BYTES {
        return Err(format!(
            "File is too large to preview ({} bytes, max 2 MB): {}",
            meta.len(),
            clean
        ));
    }
    let bytes = std::fs::read(p).map_err(|e| format!("Failed to read file: {}", e))?;
    let (decoded, _) = modules::encoding::detect_and_decode_text(&bytes);
    Ok(decoded)
}

#[tauri::command]
async fn detect_java_env(project_path: Option<String>) -> Result<JavaEnvInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::web_config::detect_java_env(project_path.as_deref())
    })
    .await
    .map_err(|e| format!("Detect Java task error: {}", e))
}

#[tauri::command]
async fn inspect_tomcat_config(
    tomcat_path: Option<String>,
    project_path: Option<String>,
) -> Result<TomcatInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::inspect_tomcat_config(
            tomcat_path.as_deref(),
            project_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Inspect Tomcat task error: {}", e))
}

#[tauri::command]
async fn activate_tomcat_users(tomcat_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::activate_tomcat_users(&tomcat_path)
    })
    .await
    .map_err(|e| format!("Activate Tomcat users task error: {}", e))?
}

#[tauri::command]
async fn update_tomcat_context(
    tomcat_path: String,
    project_path: String,
    context_path: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::ensure_tomcat_context_for_project(
            &tomcat_path,
            &project_path,
            context_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Update Tomcat context task error: {}", e))?
}

#[tauri::command]
async fn save_tomcat_context(
    tomcat_path: String,
    context_path: String,
    doc_base: String,
    old_context_path: Option<String>,
    old_source: Option<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::save_tomcat_context(
            &tomcat_path,
            &context_path,
            &doc_base,
            old_context_path.as_deref(),
            old_source.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Save Tomcat context task error: {}", e))?
}

#[tauri::command]
async fn remove_tomcat_context(
    tomcat_path: String,
    context_path: String,
    source: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::remove_tomcat_context(&tomcat_path, &context_path, &source)
    })
    .await
    .map_err(|e| format!("Remove Tomcat context task error: {}", e))?
}

#[tauri::command]
async fn detect_ant_env() -> Result<AntEnvInfo, String> {
    tauri::async_runtime::spawn_blocking(modules::ant_builder::detect_ant_env)
        .await
        .map_err(|e| format!("Detect Ant task error: {}", e))
}

#[tauri::command]
async fn scan_web_ant_project(project_path: String) -> Result<WebAntScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::ant_builder::scan_web_ant_project(&project_path)
    })
    .await
    .map_err(|e| format!("Scan Ant project task error: {}", e))
}

#[tauri::command]
async fn find_web_ant_target_properties(
    project_path: String,
    target: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::ant_builder::find_web_ant_target_properties(&project_path, &target)
    })
    .await
    .map_err(|e| format!("Find target properties task error: {}", e))
}

#[tauri::command]
async fn run_web_ant_auto_config(
    project_path: String,
    target: String,
    tomcat_root: Option<String>,
    context_path: Option<String>,
) -> Result<WebAntAutoConfigResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::ant_builder::run_web_ant_auto_config(
            &project_path,
            &target,
            tomcat_root.as_deref(),
            context_path.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Run Ant auto config task error: {}", e))?
}

#[tauri::command]
async fn run_web_ant_build(
    app: tauri::AppHandle,
    tab_id: String,
    project_path: String,
    target: String,
) -> Result<WebAntBuildResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::ant_builder::run_web_ant_build(app, tab_id, project_path, target)
    })
    .await
    .map_err(|e| format!("Run Ant build task error: {}", e))?
}

#[tauri::command]
async fn cancel_web_ant_build(tab_id: String) -> Result<bool, String> {
    modules::ant_builder::cancel_web_ant_build(&tab_id)
}

#[tauri::command]
async fn run_tomcat(
    app: tauri::AppHandle,
    tomcat_path: Option<String>,
) -> Result<TomcatCmdStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::start_tomcat_background(app, tomcat_path.as_deref())
    })
    .await
    .map_err(|e| format!("Run Tomcat task error: {}", e))?
}

#[tauri::command]
async fn stop_tomcat(app: tauri::AppHandle) -> Result<TomcatCmdStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::stop_tomcat_background(Some(&app))
    })
    .await
    .map_err(|e| format!("Stop Tomcat task error: {}", e))?
}

#[tauri::command]
async fn get_tomcat_cmd_state() -> Result<TomcatCmdStatus, String> {
    Ok(modules::tomcat_manager::get_tomcat_cmd_state())
}

#[tauri::command]
async fn clear_tomcat_cmd_logs() -> Result<(), String> {
    modules::tomcat_manager::clear_tomcat_cmd_logs();
    Ok(())
}

#[tauri::command]
async fn get_local_machine_ip() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(modules::tomcat_manager::detect_local_machine_ip)
        .await
        .map_err(|e| format!("Detect IP task error: {}", e))?
}

#[tauri::command]
async fn preview_public_ip(
    project_path: Option<String>,
    tomcat_path: Option<String>,
    check_port: Option<u16>,
) -> Result<PublicIpPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::preview_public_ip_for_port(
            project_path.as_deref(),
            tomcat_path.as_deref(),
            check_port,
        )
    })
    .await
    .map_err(|e| format!("Preview public IP task error: {}", e))?
}

#[tauri::command]
async fn apply_public_ip(
    project_path: Option<String>,
    tomcat_path: Option<String>,
    target_ip: Option<String>,
) -> Result<PublicIpResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::apply_public_ip(
            project_path.as_deref(),
            tomcat_path.as_deref(),
            target_ip.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Apply public IP task error: {}", e))?
}

#[tauri::command]
async fn open_firewall_port(port: u16) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || modules::tomcat_manager::open_firewall_port(port))
        .await
        .map_err(|e| format!("Open firewall port task error: {}", e))?
}

#[tauri::command]
async fn close_firewall_port(port: u16) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::close_firewall_port(port)
    })
    .await
    .map_err(|e| format!("Close firewall port task error: {}", e))?
}

#[tauri::command]
async fn add_port_forward(
    listen_port: u16,
    connect_address: String,
    connect_port: u16,
    mode: Option<String>,
    open_firewall: Option<bool>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::add_port_forward(
            listen_port,
            &connect_address,
            connect_port,
            mode.as_deref(),
            open_firewall.unwrap_or(true),
        )
    })
    .await
    .map_err(|e| format!("Add port forward task error: {}", e))?
}

#[tauri::command]
async fn remove_port_forward(listen_address: String, listen_port: u16) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        modules::tomcat_manager::remove_port_forward(&listen_address, listen_port)
    })
    .await
    .map_err(|e| format!("Remove port forward task error: {}", e))?
}

#[tauri::command]
async fn open_url_in_browser(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("Only http:// and https:// URLs can be opened.".to_string());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", trimmed])
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        Ok(())
    }
}

#[tauri::command]
async fn save_text_file(path: String, content: String) -> Result<String, String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.is_file() {
        return Err(format!("File does not exist: {}", clean));
    }

    let existing_bytes =
        std::fs::read(p).map_err(|e| format!("Failed to read existing file '{}': {}", clean, e))?;
    let (_, orig_enc) = modules::encoding::detect_and_decode_text(&existing_bytes);
    let lower_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let target_enc = if lower_name.ends_with(".xml") || lower_name == ".classpath" {
        modules::encoding::detect_xml_declared_encoding(&content, orig_enc)
    } else {
        orig_enc
    };

    let encoded = modules::encoding::encode_text(&content, target_enc)
        .map_err(|e| format!("Failed to encode '{}': {}", clean, e))?;

    modules::config_backup::capture(p)?;
    std::fs::write(p, encoded).map_err(|e| format!("Failed to save '{}': {}", clean, e))?;
    Ok(clean)
}

#[tauri::command]
async fn detect_file_encoding(path: String) -> Result<String, String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.is_file() {
        return Err(format!("File does not exist: {}", clean));
    }
    let bytes = std::fs::read(p).map_err(|e| format!("Failed to read '{}': {}", clean, e))?;
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(modules::encoding::detect_file_encoding_label(&bytes, &file_name).to_string())
}

#[tauri::command]
async fn convert_file_encoding(
    path: String,
    target_encoding: String,
    content: Option<String>,
) -> Result<String, String> {
    let normalized_target = match target_encoding.trim().to_lowercase().as_str() {
        "utf-8" | "utf8" => "utf-8",
        "shift-jis" | "shift_jis" | "sjis" => "shift-jis",
        "ms932" | "cp932" | "windows-31j" => "ms932",
        other => {
            return Err(format!(
                "Unsupported encoding '{}'. Supported: UTF-8, Shift-JIS, MS932.",
                other
            ));
        }
    };

    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.is_file() {
        return Err(format!("File does not exist: {}", clean));
    }

    let text = match content {
        Some(c) => c,
        None => {
            let existing_bytes =
                std::fs::read(p).map_err(|e| format!("Failed to read '{}': {}", clean, e))?;
            modules::encoding::detect_and_decode_text(&existing_bytes).0
        }
    };

    let lower_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let final_text = if lower_name.ends_with(".xml") || lower_name == ".classpath" {
        modules::encoding::update_xml_encoding_prolog(&text, normalized_target)
    } else {
        text
    };

    let target_enc = match normalized_target {
        "utf-8" => modules::encoding::TextEncoding::Utf8,
        _ => modules::encoding::TextEncoding::ShiftJis,
    };
    let encoded = modules::encoding::encode_text(&final_text, target_enc)
        .map_err(|e| format!("Failed to convert '{}' to {}: {}", clean, normalized_target, e))?;

    modules::config_backup::capture(p)?;
    std::fs::write(p, encoded).map_err(|e| format!("Failed to write '{}': {}", clean, e))?;
    Ok(normalized_target.to_string())
}

#[tauri::command]
async fn read_log_file(path: String) -> Result<LogFileReadResult, String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.is_file() {
        return Err(format!("Log file does not exist: {}", clean));
    }
    let meta = std::fs::metadata(p).map_err(|e| format!("Failed to stat log file: {}", e))?;
    let total_bytes = meta.len();
    const MAX_FULL_BYTES: u64 = 2 * 1024 * 1024;
    const TAIL_BYTES: u64 = 1024 * 1024;

    if total_bytes <= MAX_FULL_BYTES {
        let bytes = std::fs::read(p).map_err(|e| format!("Failed to read log file: {}", e))?;
        let (decoded, _) = modules::encoding::detect_and_decode_text(&bytes);
        return Ok(LogFileReadResult {
            content: decoded,
            truncated: false,
            total_bytes,
        });
    }

    let mut file =
        std::fs::File::open(p).map_err(|e| format!("Failed to open log file: {}", e))?;
    let start_pos = total_bytes.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start_pos))
        .map_err(|e| format!("Failed to seek log file: {}", e))?;
    let mut tail_buf = Vec::with_capacity(TAIL_BYTES as usize);
    file.read_to_end(&mut tail_buf)
        .map_err(|e| format!("Failed to read log tail: {}", e))?;

    let slice = if let Some(nl_pos) = tail_buf.iter().position(|&b| b == b'\n') {
        &tail_buf[nl_pos + 1..]
    } else {
        &tail_buf[..]
    };
    let (decoded, _) = modules::encoding::detect_and_decode_text(slice);

    Ok(LogFileReadResult {
        content: decoded,
        truncated: true,
        total_bytes,
    })
}

#[tauri::command]
async fn open_file_in_text_editor(path: String) -> Result<String, String> {
    modules::editor::open_file_in_text_editor(&path)
}

#[tauri::command]
async fn open_path_in_explorer(path: String) -> Result<(), String> {
    let clean = path.trim().trim_matches('"').replace('/', "\\");
    let p = Path::new(&clean);
    if !p.exists() {
        return Err(format!("Path does not exist: {}", clean));
    }
    if p.is_dir() {
        std::process::Command::new("explorer")
            .arg(&clean)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", clean))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn save_web_defaults(
    db_host: Option<String>,
    db_name: Option<String>,
    db_user: Option<String>,
    db_password: Option<String>,
    portal_domain: Option<String>,
    tomcat_root: Option<String>,
    tomcat_runtime_name: Option<String>,
) -> Result<AppSettings, String> {
    modules::settings::save_web_defaults(
        db_host.as_deref(),
        db_name.as_deref(),
        db_user.as_deref(),
        db_password.as_deref(),
        portal_domain.as_deref(),
        tomcat_root.as_deref(),
        tomcat_runtime_name.as_deref(),
    )
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    modules::environment::apply_persisted_environment();
    tauri::Builder::default()
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            add_project_history,
            remove_project_history,
            save_tabs_state,
            normalize_project_path,
            pick_folder,
            inspect_web_project,
            run_web_auto_config,
            compile_portal_java_file,
            inspect_database_config,
            test_database_connection,
            detect_java_env,
            check_system_environment,
            get_available_ants,
            get_available_jdks,
            test_ant,
            test_java,
            extract_ant,
            set_ant_env_quick,
            set_java_env_quick,
            inspect_tomcat_config,
            activate_tomcat_users,
            run_tomcat,
            stop_tomcat,
            update_tomcat_context,
            save_tomcat_context,
            remove_tomcat_context,
            detect_ant_env,
            scan_web_ant_project,
            find_web_ant_target_properties,
            run_web_ant_auto_config,
            run_web_ant_build,
            cancel_web_ant_build,
            get_tomcat_cmd_state,
            clear_tomcat_cmd_logs,
            get_local_machine_ip,
            detect_tomcat_machine_ip,
            save_tomcat_url,
            preview_public_ip,
            apply_public_ip,
            open_firewall_port,
            close_firewall_port,
            add_port_forward,
            remove_port_forward,
            open_url_in_browser,
            read_text_file,
            modules::config_backup::original_config_file,
            modules::config_backup::reset_config_file,
            modules::config_backup::clean_config_classes,
            save_text_file,
            detect_file_encoding,
            convert_file_encoding,
            read_log_file,
            open_file_in_text_editor,
            open_path_in_explorer,
            save_web_defaults
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                modules::tomcat_manager::kill_managed_tomcat_sync();
            }
        });
}

#[tauri::command]
async fn check_system_environment() -> Result<modules::environment::SystemEnvironmentInfo, String> {
    tauri::async_runtime::spawn_blocking(move || modules::environment::check_system_environment())
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_available_ants() -> Result<modules::ant_manager::AntScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::ant_manager::scan_available_ants())
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_available_jdks() -> Result<modules::jdk_manager::JdkScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::jdk_manager::scan_available_jdks())
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_ant(executable_path: String) -> Result<modules::ant_manager::AntTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::ant_manager::test_ant_executable(&executable_path))
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_java(executable_path: String) -> Result<modules::jdk_manager::JavaTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::jdk_manager::test_java_executable(&executable_path))
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn extract_ant(zip_path: String) -> Result<modules::ant_manager::ExtractAntResult, String> {
    tauri::async_runtime::spawn_blocking(move || modules::ant_manager::extract_bundled_ant(&zip_path))
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_ant_env_quick(ant_path: String) -> Result<modules::environment::SystemEnvironmentInfo, String> {
    tauri::async_runtime::spawn_blocking(move || modules::environment::set_ant_environment_quick(&ant_path))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_java_env_quick(java_path: String) -> Result<modules::environment::SystemEnvironmentInfo, String> {
    tauri::async_runtime::spawn_blocking(move || modules::environment::set_java_environment_quick(&java_path))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn detect_tomcat_machine_ip() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(modules::tomcat_manager::detect_tomcat_machine_ip).await.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save_tomcat_url(tomcat_path: String, project_path: Option<String>, target_url: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || modules::tomcat_manager::save_tomcat_url(&tomcat_path, project_path.as_deref(), &target_url)).await.map_err(|e| e.to_string())?
}
