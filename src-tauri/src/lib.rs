mod modules;

use modules::db_manager::{DatabaseConfigInfo, DatabaseTestResult};
use modules::settings::{AppSettings, NormalizedProjectPath};
use modules::web_config::{WebAutoConfigRequest, WebAutoConfigResult, WebProjectInspection};
use std::path::Path;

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
            inspect_database_config,
            test_database_connection,
            read_text_file,
            open_file_in_text_editor,
            open_path_in_explorer,
            save_web_defaults
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
