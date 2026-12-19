#[cfg(target_os = "windows")]
use std::path::PathBuf;

#[cfg(target_os = "windows")]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(target_os = "windows")]
const VALUE_NAME: &str = "AgenaHub";

/// Включён ли автозапуск (текущий exe прописан в HKCU\...\Run).
#[cfg(target_os = "windows")]
pub fn is_enabled() -> bool {
    let Some(exe) = current_exe() else { return false; };
    let Some(value) = read_value() else { return false; };
    normalize(&value) == normalize(&quote(&exe))
}

#[cfg(not(target_os = "windows"))]
pub fn is_enabled() -> bool {
    false
}

/// Включить или выключить автозапуск. Возвращает текст ошибки для UI.
#[cfg(target_os = "windows")]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    use std::process::Command;
    if enabled {
        let exe = current_exe().ok_or_else(|| "не удалось определить путь к exe".to_owned())?;
        let value = quote(&exe);
        let status = Command::new("reg")
            .args(["add", &format!("HKCU\\{RUN_KEY}"), "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &value, "/f"])
            .status()
            .map_err(|e| format!("не удалось запустить reg: {e}"))?;
        if status.success() { Ok(()) } else { Err("reg add завершился с ошибкой".to_owned()) }
    } else {
        let status = Command::new("reg")
            .args(["delete", &format!("HKCU\\{RUN_KEY}"), "/v", VALUE_NAME, "/f"])
            .status()
            .map_err(|e| format!("не удалось запустить reg: {e}"))?;
        // если значения не было — это не ошибка для пользователя
        if status.success() || read_value().is_none() { Ok(()) } else { Err("reg delete завершился с ошибкой".to_owned()) }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_enabled(_enabled: bool) -> Result<(), String> {
    Err("автозапуск поддерживается только на Windows".to_owned())
}

#[cfg(target_os = "windows")]
fn current_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

#[cfg(target_os = "windows")]
fn quote(path: &PathBuf) -> String {
    format!("\"{}\"", path.display())
}

#[cfg(target_os = "windows")]
fn normalize(s: &str) -> String {
    s.trim().trim_matches('"').to_ascii_lowercase()
}

#[cfg(target_os = "windows")]
fn read_value() -> Option<String> {
    use std::process::Command;
    let out = Command::new("reg")
        .args(["query", &format!("HKCU\\{RUN_KEY}"), "/v", VALUE_NAME])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Lines like: "    AgenaHub    REG_SZ    "C:\...\agena-hub.exe""
    for line in text.lines() {
        if line.to_ascii_lowercase().contains(&VALUE_NAME.to_ascii_lowercase()) && line.contains("REG_SZ") {
            if let Some(pos) = line.find("REG_SZ") {
                let value = line[pos + "REG_SZ".len()..].trim();
                if !value.is_empty() {
                    return Some(value.to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn normalize_trims_quotes() {
        #[cfg(target_os = "windows")]
        {
            assert_eq!(super::normalize(r#""C:\A\B.exe""#), r"c:\a\b.exe");
        }
    }
}
