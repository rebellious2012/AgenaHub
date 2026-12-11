//! Журнал событий задач и уведомлений.
//!
//! Append-only JSONL в `%APPDATA%\AgenaHub\history.jsonl`. Храним только
//! последние [`MAX_ENTRIES`] записей — файл не растёт бесконечно. История нужна
//! для аналитики: что агенты присылали, что выполнили и когда.

use std::path::Path;

/// Сколько последних записей оставляем в файле.
pub const MAX_ENTRIES: usize = 2000;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// Unix-время события.
    pub ts: i64,
    /// Например, `task_added`, `task_completed`, `notification_expired`.
    pub event: String,
    pub id: String,
    pub text: String,
    /// Только для `notification_added`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_seconds: Option<u64>,
}

impl Entry {
    pub fn new(event: &str, id: &str, text: &str) -> Self {
        Self {
            ts: now(),
            event: event.to_owned(),
            id: id.to_owned(),
            text: text.to_owned(),
            ttl_seconds: None,
        }
    }

    pub fn with_ttl(mut self, ttl_seconds: Option<u64>) -> Self {
        self.ttl_seconds = ttl_seconds;
        self
    }
}

/// Дописывает событие в журнал и подрезает файл до [`MAX_ENTRIES`] строк.
pub fn append(entry: &Entry) {
    let Some(path) = storage_path() else { return };

    if let Some(dir) = path.parent()
        && let Err(err) = std::fs::create_dir_all(dir)
    {
        eprintln!("не удалось создать папку истории: {err}");
        return;
    }

    let line = match serde_json::to_string(entry) {
        Ok(line) => line,
        Err(err) => {
            eprintln!("не удалось собрать запись истории: {err}");
            return;
        }
    };

    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(mut file) => {
            use std::io::Write;
            if let Err(err) = writeln!(file, "{line}") {
                eprintln!("не удалось записать историю: {err}");
                return;
            }
        }
        Err(err) => {
            eprintln!("не удалось открыть {}: {err}", path.display());
            return;
        }
    }

    trim(&path);
}

/// Последние записи в хронологическом порядке (старые сверху).
pub fn list(limit: Option<usize>) -> Vec<Entry> {
    let Some(path) = storage_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };

    let mut entries = parse(&text);
    if let Some(limit) = limit {
        let from = entries.len().saturating_sub(limit);
        entries.drain(..from);
    }
    entries
}

/// Разбирает JSONL; битые строки пропускает, чтобы одна ошибка не прятала всё.
fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| serde_json::from_str(line.trim()).ok())
        .collect()
}

/// Возвращает новое содержимое файла, если строк больше, чем [`MAX_ENTRIES`].
fn trimmed(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() <= MAX_ENTRIES {
        return None;
    }

    let mut out = lines[lines.len() - MAX_ENTRIES..].join("\n");
    out.push('\n');
    Some(out)
}

fn trim(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Some(trimmed) = trimmed(&text) else {
        return;
    };

    let tmp = path.with_extension("jsonl.tmp");
    if let Err(err) = std::fs::write(&tmp, trimmed) {
        eprintln!("не удалось записать {}: {err}", tmp.display());
        return;
    }

    // На Windows rename не перезаписывает существующий файл.
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        if let Err(err) = std::fs::rename(&tmp, path) {
            eprintln!("не удалось подрезать {}: {err}", path.display());
        }
    }
}

fn storage_path() -> Option<std::path::PathBuf> {
    Some(crate::config::data_dir()?.join("history.jsonl"))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> String {
        format!(r#"{{"ts":{n},"event":"task_added","id":"{n}","text":"задача {n}"}}"#)
    }

    #[test]
    fn entry_serializes_optional_ttl() {
        let without = serde_json::to_value(Entry::new("task_added", "t1", "текст")).expect("json");
        assert!(without.get("ttl_seconds").is_none());

        let with = serde_json::to_value(
            Entry::new("notification_added", "n1", "текст").with_ttl(Some(300)),
        )
        .expect("json");
        assert_eq!(with["ttl_seconds"], 300);
    }

    #[test]
    fn parse_skips_broken_lines() {
        let text = format!("{}\n{{ битый\n{}\n", line(1), line(2));
        let entries = parse(&text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "1");
        assert_eq!(entries[1].id, "2");
    }

    #[test]
    fn keeps_only_last_entries() {
        let max: String = (0..MAX_ENTRIES).map(|n| format!("{}\n", line(n))).collect();
        assert!(trimmed(&max).is_none());

        let extra = 5;
        let text: String = (0..MAX_ENTRIES + extra).map(|n| format!("{}\n", line(n))).collect();
        let cut = trimmed(&text).expect("обрезано");
        let entries = parse(&cut);
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].id, extra.to_string());
        assert_eq!(
            entries[MAX_ENTRIES - 1].id,
            (MAX_ENTRIES + extra - 1).to_string()
        );
    }

    #[test]
    fn list_limit_keeps_newest() {
        let text: String = (0..5).map(|n| format!("{}\n", line(n))).collect();
        let mut entries = parse(&text);
        let from = entries.len().saturating_sub(2);
        entries.drain(..from);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].id, "4");
    }
}
