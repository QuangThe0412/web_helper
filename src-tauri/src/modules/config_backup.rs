//! Byte-exact originals survive preview reloads and application restarts.
use std::{fs, path::{Path, PathBuf}, sync::Mutex};
use serde::{Deserialize, Serialize};
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct Original { path: String, bytes: Vec<u8> }

fn identity(path: &Path) -> Result<String, String> {
    Ok(fs::canonicalize(path).map_err(|e| e.to_string())?.to_string_lossy().to_lowercase())
}
fn location(key: &str) -> Result<PathBuf, String> {
    let mut hash = 14695981039346656037u64;
    for b in key.bytes() { hash = (hash ^ b as u64).wrapping_mul(1099511628211); }
    let root = PathBuf::from(std::env::var_os("APPDATA").ok_or("APPDATA unavailable")?)
        .join("web_helper").join("config-originals");
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Ok(root.join(format!("{:016x}.json", hash)))
}
fn load(path: &Path) -> Result<Option<Original>, String> {
    let key = identity(path)?;
    let backup = location(&key)?;
    if !backup.exists() { return Ok(None); }
    let value: Original = serde_json::from_slice(&fs::read(backup).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    if value.path != key { return Err("Original snapshot path mismatch".into()); }
    Ok(Some(value))
}
pub fn capture(path: &Path) -> Result<(), String> {
    let _lock = LOCK.lock().map_err(|e| e.to_string())?;
    if load(path)?.is_some() { return Ok(()); }
    let key = identity(path)?;
    let backup = location(&key)?;
    let original = Original { path: key, bytes: fs::read(path).map_err(|e| e.to_string())? };
    let temporary = backup.with_extension("tmp");
    fs::write(&temporary, serde_json::to_vec(&original).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(temporary, backup).map_err(|e| e.to_string())
}
#[tauri::command]
pub fn original_config_file(path: String) -> Result<String, String> {
    let path = Path::new(&path);
    capture(path)?;
    let original = load(path)?.ok_or("Original unavailable")?;
    Ok(super::encoding::detect_and_decode_text(&original.bytes).0)
}
#[tauri::command]
pub fn reset_config_file(path: String, fallback: Option<String>) -> Result<(), String> {
    let path = Path::new(&path);
    let bytes = if let Some(original) = load(path)? { original.bytes } else {
        let content = fallback.ok_or("No original snapshot available")?;
        let current = fs::read(path).map_err(|e| e.to_string())?;
        super::encoding::encode_text(&content, super::encoding::detect_and_decode_text(&current).1)?
    };
    fs::write(path, &bytes).map_err(|e| e.to_string())?;
    if fs::read(path).map_err(|e| e.to_string())? != bytes { return Err("Reset verification failed".into()); }
    Ok(())
}

/// Remove only this Java source's compiled class and nested classes.
#[tauri::command]
pub fn clean_config_classes(project_path: String, source_path: String) -> Result<usize, String> {
    let base = fs::canonicalize(project_path).map_err(|e| e.to_string())?;
    let source = fs::canonicalize(source_path).map_err(|e| e.to_string())?;
    if !source.starts_with(&base) { return Err("Source is outside project".into()); }
    let output = base.join("WebContent/WEB-INF/classes");
    if !output.is_dir() { return Ok(0); }
    let output = fs::canonicalize(output).map_err(|e| e.to_string())?;
    if !output.starts_with(&base) { return Err("Class output is outside project".into()); }
    if source.file_name().and_then(|v| v.to_str()) == Some("propertie.location") || source.file_name().and_then(|v| v.to_str()) == Some("web.xml") {
        let deployed = output.join("propertie.location");
        if deployed.is_file() {
            let deployed = fs::canonicalize(deployed).map_err(|e| e.to_string())?;
            if !deployed.starts_with(&output) { return Err("Deployed properties are outside class output".into()); }
            if load(&deployed)?.is_some() { reset_config_file(deployed.to_string_lossy().into_owned(), None)?; }
        }
    }
    if source.extension().and_then(|v| v.to_str()) != Some("java") { return Ok(0); }
    let source_root = base.join("src/main/java");
    let relative = source.strip_prefix(&source_root).map_err(|e| e.to_string())?;
    let target = output.join(relative).with_extension("class");
    let parent = target.parent().ok_or("Invalid class path")?;
    if !parent.is_dir() { return Ok(0); }
    let stem = target.file_stem().ok_or("Invalid class name")?.to_string_lossy();
    let nested = format!("{}$", stem);
    let mut count = 0;
    for item in fs::read_dir(parent).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let candidate = item.path();
        let name = candidate.file_stem().unwrap_or_default().to_string_lossy();
        if candidate.extension().and_then(|v| v.to_str()) != Some("class") || !(name == stem || name.starts_with(&nested)) { continue; }
        let resolved = fs::canonicalize(&candidate).map_err(|e| e.to_string())?;
        if !resolved.starts_with(&output) { return Err("Class is outside project output".into()); }
        fs::remove_file(&candidate).map_err(|e| e.to_string())?;
        count += 1;
    }
    Ok(count)
}
