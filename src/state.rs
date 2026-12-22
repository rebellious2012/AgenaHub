//! Задачи и уведомления, которые добавляют агенты через локальный API.
//!
//! Состояние одно на весь процесс: его делят поток API и UI.

use crate::history;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub type SharedState = Arc<RwLock<AppState>>;

pub const MAX_TITLE_LEN: usize = 128;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Task {
    pub id: String,
    /// Короткий заголовок (до 128 символов). Поддерживает старое поле `text`.
    #[serde(default, alias = "text")]
    pub title: String,
    /// Необязательное подробное описание.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub created_at: i64,
    /// Когда задачу отметили выполненной. Выполненные задачи видны до конца
    /// текущих суток, потом исчезают, чтобы не копились в виджете.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Notification {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub created_at: i64,
    /// Unix-время, после которого уведомление пропадает.
    #[serde(default)]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AppState {
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub notifications: Vec<Notification>,
}

/// Копия состояния для отрисовки — под блокировкой не рисуем.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub tasks: Vec<Task>,
    pub notifications: Vec<Notification>,
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.notifications.is_empty()
    }

    pub fn row_count(&self) -> usize {
        self.tasks.len() + self.notifications.len()
    }
}

impl Task {
    /// Задача выполнена раньше сегодняшнего дня (или время отметки неизвестно).
    fn done_before(&self, now: i64) -> bool {
        if !self.done {
            return false;
        }

        match (self.done_at.and_then(local_day), local_day(now)) {
            (Some(done), Some(today)) => done < today,
            // Битая или отсутствующая отметка — считаем, что задача старая.
            _ => true,
        }
    }
}

impl AppState {
    /// Читает `tasks.json`; битый или отсутствующий файл — пустое состояние.
    pub fn load() -> Self {
        let Some(path) = storage_path() else {
            return Self::default();
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => return Self::default(),
        };

        match serde_json::from_str::<Self>(&text) {
            Ok(state) => state,
            Err(err) => {
                eprintln!("не удалось прочитать {}: {err}", path.display());
                Self::default()
            }
        }
    }

    /// Атомарно сохраняет состояние: сначала temp-файл, потом rename.
    pub fn save(&self) {
        let Some(path) = storage_path() else { return };

        if let Some(dir) = path.parent()
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            eprintln!("не удалось создать папку состояния: {err}");
            return;
        }

        let json = match serde_json::to_string_pretty(self) {
            Ok(json) => json,
            Err(err) => {
                eprintln!("не удалось собрать состояние: {err}");
                return;
            }
        };

        let tmp = path.with_extension("json.tmp");
        if let Err(err) = std::fs::write(&tmp, json) {
            eprintln!("не удалось записать {}: {err}", tmp.display());
            return;
        }

        // На Windows rename не перезаписывает существующий файл.
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&path);
            if let Err(err) = std::fs::rename(&tmp, &path) {
                eprintln!("не удалось сохранить {}: {err}", path.display());
            }
        }
    }

    /// Убирает просроченные уведомления и задачи, выполненные в прошлые сутки.
    /// Возвращает, изменилось ли состояние, и события для журнала
    /// (истёкшие уведомления и авто-удалённые задачи).
    fn prune(&mut self) -> (bool, Vec<history::Entry>) {
        let now = now();
        let was = self.tasks.len() + self.notifications.len();
        let mut expired = Vec::new();

        self.notifications.retain(|note| {
            let alive = note.expires_at.is_none_or(|expires| expires > now);
            if !alive {
                expired.push(history::Entry::new(
                    "notification_expired",
                    &note.id,
                    &note.text,
                ));
            }
            alive
        });
        self.tasks.retain(|task| {
            let old = task.done_before(now);
            if old {
                expired.push(history::Entry::new("task_expired", &task.id, &task.title));
            }
            !old
        });

        let changed = self.tasks.len() + self.notifications.len() != was;
        (changed, expired)
    }
}

/// Чистит состояние под блокировкой: пишет в журнал истёкшие уведомления
/// и авто-удалённые задачи, сохраняет файл, если что-то изменилось.
fn prune_and_save(state: &mut AppState) -> bool {
    let (changed, expired) = state.prune();
    if !changed {
        return false;
    }

    state.save();
    for entry in &expired {
        history::append(entry);
    }
    true
}

/// Блокировка «на запись» — состояние меняется только через неё.
fn lock(shared: &SharedState) -> std::sync::RwLockWriteGuard<'_, AppState> {
    shared
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn snapshot(shared: &SharedState) -> Snapshot {
    let mut state = lock(shared);
    prune_and_save(&mut state);

    Snapshot {
        tasks: state.tasks.clone(),
        notifications: state.notifications.clone(),
    }
}

fn clean_optional(text: Option<String>) -> Option<String> {
    text.and_then(|t| {
        let trimmed = t.trim().to_owned();
        if trimmed.is_empty() { None } else { Some(trimmed) }
    })
}

fn normalize_title(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_TITLE_LEN {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_TITLE_LEN.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Добавляет задачу. `description` — необязательное подробное описание.
/// Если заголовок длиннее [`MAX_TITLE_LEN`], остаток автоматически попадает
/// в описание, чтобы старые агенты, передающие один длинный `text`, ничего не теряли.
pub fn add_task(shared: &SharedState, title: String, description: Option<String>) -> Task {
    let trimmed = title.trim();
    let overflow = if trimmed.chars().count() > MAX_TITLE_LEN {
        clean_optional(Some(
            trimmed.chars().skip(MAX_TITLE_LEN - 1).collect::<String>(),
        ))
    } else {
        None
    };
    let task = Task {
        id: new_id(),
        title: normalize_title(trimmed),
        description: clean_optional(description).or(overflow),
        done: false,
        created_at: now(),
        done_at: None,
    };

    let mut state = lock(shared);
    let (_, expired) = state.prune();
    state.tasks.push(task.clone());
    state.save();
    for entry in &expired {
        history::append(entry);
    }
    history::append(&history::Entry::new("task_added", &task.id, &task.title));
    task
}

pub fn list_tasks(shared: &SharedState) -> Vec<Task> {
    let mut state = lock(shared);
    prune_and_save(&mut state);
    state.tasks.clone()
}

pub fn set_task_done(shared: &SharedState, id: &str, done: bool) -> bool {
    let mut state = lock(shared);
    let mut event = None;

    let found = match state.tasks.iter_mut().find(|task| task.id == id) {
        Some(task) => {
            if task.done != done {
                task.done = done;
                task.done_at = if done { Some(now()) } else { None };
                event = Some(history::Entry::new(
                    if done { "task_completed" } else { "task_reopened" },
                    &task.id,
                    &task.title,
                ));
            }
            true
        }
        None => false,
    };

    if found {
        state.save();
        if let Some(event) = event {
            history::append(&event);
        }
    }
    found
}

pub fn delete_task(shared: &SharedState, id: &str) -> bool {
    let mut state = lock(shared);
    let Some(index) = state.tasks.iter().position(|task| task.id == id) else {
        return false;
    };

    let task = state.tasks.remove(index);
    state.save();
    history::append(&history::Entry::new("task_deleted", &task.id, &task.title));
    true
}

pub fn add_notification(shared: &SharedState, text: String, ttl_seconds: Option<u64>) -> Notification {
    let created_at = now();
    let notification = Notification {
        id: new_id(),
        text,
        created_at,
        expires_at: ttl_seconds.map(|ttl| created_at + ttl as i64),
    };

    let mut state = lock(shared);
    let (_, expired) = state.prune();
    state.notifications.push(notification.clone());
    state.save();
    for entry in &expired {
        history::append(entry);
    }
    history::append(
        &history::Entry::new("notification_added", &notification.id, &notification.text)
            .with_ttl(ttl_seconds),
    );
    notification
}

pub fn list_notifications(shared: &SharedState) -> Vec<Notification> {
    let mut state = lock(shared);
    prune_and_save(&mut state);
    state.notifications.clone()
}

pub fn delete_notification(shared: &SharedState, id: &str) -> bool {
    let mut state = lock(shared);
    let Some(index) = state.notifications.iter().position(|note| note.id == id) else {
        return false;
    };

    let notification = state.notifications.remove(index);
    state.save();
    history::append(&history::Entry::new(
        "notification_dismissed",
        &notification.id,
        &notification.text,
    ));
    true
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Локальная календарная дата для unix-времени.
fn local_day(timestamp: i64) -> Option<chrono::NaiveDate> {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|utc| utc.with_timezone(&chrono::Local).date_naive())
}

fn storage_path() -> Option<PathBuf> {
    Some(crate::config::data_dir()?.join("tasks.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with(expires_in: i64) -> AppState {
        AppState {
            notifications: vec![Notification {
                id: "n1".to_owned(),
                text: "тест".to_owned(),
                created_at: now(),
                expires_at: Some(now() + expires_in),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn prunes_only_expired_notifications() {
        let mut live = state_with(60);
        let (changed, events) = live.prune();
        assert!(!changed);
        assert!(events.is_empty());
        assert_eq!(live.notifications.len(), 1);

        let mut expired = state_with(-1);
        let (changed, events) = expired.prune();
        assert!(changed);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "notification_expired");
        assert!(expired.notifications.is_empty());
    }

    #[test]
    fn notification_without_ttl_lives_forever() {
        let mut state = AppState {
            notifications: vec![Notification {
                id: "n1".to_owned(),
                text: "без ttl".to_owned(),
                created_at: now(),
                expires_at: None,
            }],
            ..Default::default()
        };
        let (changed, events) = state.prune();
        assert!(!changed);
        assert!(events.is_empty());
        assert_eq!(state.notifications.len(), 1);
    }

    #[test]
    fn state_json_roundtrip() {
        let state = AppState {
            tasks: vec![Task {
                id: "t1".to_owned(),
                title: "сделать".to_owned(),
                description: Some("подробности".to_owned()),
                done: true,
                created_at: 42,
                done_at: Some(43),
            }],
            notifications: Vec::new(),
        };
        let json = serde_json::to_string(&state).expect("serialize");
        let parsed: AppState = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.tasks.len(), 1);
        assert_eq!(parsed.tasks[0].title, "сделать");
        assert_eq!(parsed.tasks[0].description.as_deref(), Some("подробности"));
        assert!(parsed.tasks[0].done);
        assert_eq!(parsed.tasks[0].done_at, Some(43));
    }

    /// Полдень указанной локальной даты — так тесты не зависят от перехода суток.
    fn noon(date: chrono::NaiveDate) -> i64 {
        use chrono::TimeZone;
        chrono::Local
            .from_local_datetime(&date.and_hms_opt(12, 0, 0).expect("12:00"))
            .single()
            .expect("однозначное локальное время")
            .timestamp()
    }

    fn task(done: bool, done_at: Option<i64>) -> Task {
        Task {
            id: "t".to_owned(),
            title: "задача".to_owned(),
            description: None,
            done,
            created_at: 0,
            done_at,
        }
    }

    #[test]
    fn done_task_disappears_next_day() {
        let today = chrono::Local::now().date_naive();
        let yesterday = today.pred_opt().expect("вчера");
        let now = noon(today);

        assert!(task(true, Some(noon(yesterday))).done_before(now));
        assert!(!task(true, Some(noon(today))).done_before(now));
        assert!(!task(false, None).done_before(now));
    }

    #[test]
    fn prune_drops_only_old_done_tasks() {
        let today = chrono::Local::now().date_naive();
        let yesterday = today.pred_opt().expect("вчера");

        let mut state = AppState {
            tasks: vec![
                task(true, Some(noon(yesterday))),
                task(true, Some(noon(today))),
                task(false, None),
            ],
            notifications: Vec::new(),
        };

        let (changed, events) = state.prune();
        assert!(changed);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event, "task_expired");
        assert_eq!(state.tasks.len(), 2);
        assert!(state.tasks.iter().all(|task| !task.done || task.done_at.is_some()));
        assert!(state.tasks.iter().any(|task| !task.done));
    }

    #[test]
    fn done_task_without_timestamp_is_treated_as_old() {
        assert!(task(true, None).done_before(now()));
    }

    #[test]
    fn title_is_limited_and_overflow_goes_to_description() {
        let long: String = std::iter::repeat_n('а', MAX_TITLE_LEN + 25).collect();
        let shared = Arc::new(RwLock::new(AppState::default()));
        let task = add_task(&shared, long.clone(), None);
        assert_eq!(task.title.chars().count(), MAX_TITLE_LEN);
        assert!(task.title.ends_with('…'));
        assert_eq!(
            task.description.as_deref(),
            Some(long.chars().skip(MAX_TITLE_LEN - 1).collect::<String>().trim())
        );
    }

    #[test]
    fn explicit_description_is_kept_and_blank_becomes_none() {
        let shared = Arc::new(RwLock::new(AppState::default()));
        let task = add_task(&shared, "  Коротко  ".to_owned(), Some("   ".to_owned()));
        assert_eq!(task.title, "Коротко");
        assert_eq!(task.description, None);

        let task = add_task(&shared, "Заголовок".to_owned(), Some(" Подробно ".to_owned()));
        assert_eq!(task.description.as_deref(), Some("Подробно"));
    }

    #[test]
    fn old_task_json_with_text_field_still_loads() {
        let json = r#"{"tasks":[{"id":"t1","text":"старая задача"}],"notifications":[]}"#;
        let state: AppState = serde_json::from_str(json).expect("load old format");
        assert_eq!(state.tasks.len(), 1);
        assert_eq!(state.tasks[0].title, "старая задача");
        assert_eq!(state.tasks[0].description, None);
    }
}
