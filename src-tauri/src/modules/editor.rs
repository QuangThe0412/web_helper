use std::path::{Path, PathBuf};
use std::process::Command;

/// Extract executable path from a Windows shell `open\command` string.
pub fn extract_exe_from_shell_command(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_quote) = after_quote.find('"') {
            let candidate = after_quote[..end_quote].trim();
            if !candidate.is_empty() {
                return Some(candidate.to_string());
            }
        }
    }

    let lower = trimmed.to_lowercase();
    if let Some(exe_idx) = lower.find(".exe") {
        let candidate = trimmed[..exe_idx + 4].trim();
        if !candidate.is_empty() {
            return Some(candidate.to_string());
        }
    }

    trimmed
        .split_whitespace()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

#[cfg(target_os = "windows")]
fn read_windows_registry_default_str(root_hkey: isize, subkey: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hKey: isize,
            lpSubKey: *const u16,
            ulOptions: u32,
            samDesired: u32,
            phkResult: *mut isize,
        ) -> i32;
        fn RegQueryValueExW(
            hKey: isize,
            lpValueName: *const u16,
            lpReserved: *mut u32,
            lpType: *mut u32,
            lpData: *mut u8,
            lpcbData: *mut u32,
        ) -> i32;
        fn RegCloseKey(hKey: isize) -> i32;
    }

    const KEY_READ: u32 = 0x20019;
    const REG_SZ: u32 = 1;
    const REG_EXPAND_SZ: u32 = 2;

    let subkey_w: Vec<u16> = OsStr::new(subkey)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey: isize = 0;
    let status = unsafe { RegOpenKeyExW(root_hkey, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 || hkey == 0 {
        return None;
    }

    let mut val_type: u32 = 0;
    let mut data_len: u32 = 0;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut data_len,
        )
    };
    if q1 != 0 || data_len < 2 || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
        unsafe { RegCloseKey(hkey) };
        return None;
    }

    let mut buf = vec![0u16; (data_len as usize).div_ceil(2)];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut val_type,
            buf.as_mut_ptr() as *mut u8,
            &mut data_len,
        )
    };
    unsafe { RegCloseKey(hkey) };
    if q2 != 0 {
        return None;
    }

    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let raw = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if raw.is_empty() {
        None
    } else {
        Some(raw)
    }
}

#[cfg(target_os = "windows")]
fn collect_registered_exe_candidates(exe_name: &str, out: &mut Vec<PathBuf>) {
    const HKEY_CLASSES_ROOT: isize = -2147483648;
    const HKEY_CURRENT_USER: isize = -2147483647;
    const HKEY_LOCAL_MACHINE: isize = -2147483646;

    let app_paths_subkey = format!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{}",
        exe_name
    );
    let wow_subkey = format!(
        "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{}",
        exe_name
    );
    for (root, key) in [
        (HKEY_CURRENT_USER, app_paths_subkey.as_str()),
        (HKEY_LOCAL_MACHINE, app_paths_subkey.as_str()),
        (HKEY_LOCAL_MACHINE, wow_subkey.as_str()),
    ] {
        if let Some(val) = read_windows_registry_default_str(root, key) {
            if let Some(exe) = extract_exe_from_shell_command(&val) {
                out.push(PathBuf::from(exe));
            }
        }
    }

    let app_cmd_subkey = format!("Applications\\{}\\shell\\open\\command", exe_name);
    if let Some(val) = read_windows_registry_default_str(HKEY_CLASSES_ROOT, &app_cmd_subkey) {
        if let Some(exe) = extract_exe_from_shell_command(&val) {
            out.push(PathBuf::from(exe));
        }
    }
}

/// Select the highest-priority existing text editor executable across Sakura -> Notepad++ -> OS Notepad.
pub fn resolve_preferred_text_editor_from_candidates(
    sakura_candidates: &[PathBuf],
    npp_candidates: &[PathBuf],
    notepad_candidates: &[PathBuf],
) -> String {
    for group in [sakura_candidates, npp_candidates, notepad_candidates] {
        for cand in group {
            if cand.is_file() {
                return cand.to_string_lossy().to_string();
            }
        }
    }
    "notepad.exe".to_string()
}

/// Resolve preferred text editor executable on Windows: Sakura -> Notepad++ -> OS Notepad.
pub fn resolve_preferred_text_editor() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut sakura_candidates: Vec<PathBuf> = Vec::new();
        let mut npp_candidates: Vec<PathBuf> = Vec::new();
        let mut notepad_candidates: Vec<PathBuf> = Vec::new();

        collect_registered_exe_candidates("sakura.exe", &mut sakura_candidates);
        collect_registered_exe_candidates("notepad++.exe", &mut npp_candidates);

        if let Some(path_os) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_os) {
                sakura_candidates.push(dir.join("sakura.exe"));
                npp_candidates.push(dir.join("notepad++.exe"));
            }
        }

        let pf = std::env::var("ProgramFiles").ok();
        let pf86 = std::env::var("ProgramFiles(x86)").ok();
        let local_app = std::env::var("LOCALAPPDATA").ok();
        let user_prof = std::env::var("USERPROFILE").ok();

        for base in pf86.iter().chain(pf.iter()) {
            let bp = Path::new(base);
            sakura_candidates.push(bp.join("sakura").join("sakura.exe"));
            sakura_candidates.push(bp.join("SakuraEditor").join("sakura.exe"));
            npp_candidates.push(bp.join("Notepad++").join("notepad++.exe"));
        }
        if let Some(ref la) = local_app {
            let lap = Path::new(la);
            sakura_candidates.push(lap.join("Programs").join("sakura").join("sakura.exe"));
            sakura_candidates.push(lap.join("sakura").join("sakura.exe"));
            npp_candidates.push(lap.join("Programs").join("Notepad++").join("notepad++.exe"));
            npp_candidates.push(lap.join("Notepad++").join("notepad++.exe"));
        }
        if let Some(ref up) = user_prof {
            let upp = Path::new(up);
            sakura_candidates.push(upp.join("scoop").join("shims").join("sakura.exe"));
            sakura_candidates.push(
                upp.join("scoop")
                    .join("apps")
                    .join("sakura")
                    .join("current")
                    .join("sakura.exe"),
            );
            npp_candidates.push(upp.join("scoop").join("shims").join("notepad++.exe"));
            npp_candidates.push(
                upp.join("scoop")
                    .join("apps")
                    .join("notepadplusplus")
                    .join("current")
                    .join("notepad++.exe"),
            );
        }

        for root in ["C:\\", "D:\\"] {
            let rp = Path::new(root);
            sakura_candidates.push(rp.join("sakura").join("sakura.exe"));
            sakura_candidates.push(rp.join("tools").join("sakura").join("sakura.exe"));
            npp_candidates.push(rp.join("Notepad++").join("notepad++.exe"));
        }

        if let Ok(win_dir) = std::env::var("WINDIR") {
            let wp = Path::new(&win_dir);
            notepad_candidates.push(wp.join("System32").join("notepad.exe"));
            notepad_candidates.push(wp.join("notepad.exe"));
        }

        resolve_preferred_text_editor_from_candidates(
            &sakura_candidates,
            &npp_candidates,
            &notepad_candidates,
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        "notepad.exe".to_string()
    }
}

/// Open a file purely as plain text using editor priority (Sakura -> Notepad++ -> OS Notepad).
pub fn open_file_in_text_editor(path: &str) -> Result<String, String> {
    let clean = path.trim().trim_matches('"');
    #[cfg(target_os = "windows")]
    let target_str = clean.replace('/', "\\");
    #[cfg(not(target_os = "windows"))]
    let target_str = clean.to_string();

    let p = Path::new(&target_str);
    if !p.is_file() {
        return Err(format!("File does not exist: {}", target_str));
    }

    #[cfg(target_os = "windows")]
    {
        let editor = resolve_preferred_text_editor();
        Command::new(&editor)
            .arg(&target_str)
            .spawn()
            .map_err(|e| format!("Failed to launch text editor '{}': {}", editor, e))?;
        Ok(target_str)
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-t", &target_str])
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
        Ok(target_str)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(&target_str)
            .spawn()
            .map_err(|e| format!("Failed to open file: {}", e))?;
        Ok(target_str)
    }
}
