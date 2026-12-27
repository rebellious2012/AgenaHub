//! Настройки AgenaHub: позиция окна и выбранный город.
//!
//! Хранятся в `%APPDATA%\AgenaHub\config.json`. Старый `window.json`
//! (там была только позиция) читается как запасной вариант. Если на машине
//! осталась папка прежней версии (`weather-widget`), данные переезжают сами.

use std::path::{Path, PathBuf};

/// Город по умолчанию: Дрезденко, Польша.
pub const DEFAULT_CITY: &str = "Дрезденко";
pub const DEFAULT_LATITUDE: f64 = 52.83831;
pub const DEFAULT_LONGITUDE: f64 = 15.83079;

/// Порт локального API по умолчанию; если занят, виджет выберет следующий.
pub const DEFAULT_API_PORT: u16 = 8731;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Config {
    /// Левый верхний угол окна, если уже известен.
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default = "default_city")]
    pub city: String,
    #[serde(default = "default_latitude")]
    pub latitude: f64,
    #[serde(default = "default_longitude")]
    pub longitude: f64,
    /// Порт локального API для агентов.
    #[serde(default)]
    pub api_port: Option<u16>,
    /// Случайный токен, без которого API не отвечает.
    #[serde(default)]
    pub api_token: Option<String>,
    /// Секретный iCal-адрес Google Calendar (только чтение).
    #[serde(default)]
    pub calendar_ics_url: Option<String>,
    /// Выводить окно на передний план при новой задаче/уведомлении.
    #[serde(default = "default_true")]
    pub bring_to_front: bool,
    /// Играть звук ICQ при новой задаче/уведомлении.
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            city: default_city(),
            latitude: default_latitude(),
            longitude: default_longitude(),
            api_port: Some(DEFAULT_API_PORT),
            api_token: None,
            calendar_ics_url: None,
            bring_to_front: true,
            sound_enabled: true,
        }
    }
}

impl Config {
    /// Читает настройки с диска. Битый или отсутствующий файл — значения по умолчанию.
    pub fn load() -> Self {
        for path in config_paths() {
            let text = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(_) => continue,
            };

            match serde_json::from_str::<Self>(&text) {
                Ok(config) => return config.sanitized(),
                Err(err) => eprintln!("не удалось прочитать {}: {err}", path.display()),
            }
        }

        Self::default()
    }

    /// Сохраняет настройки рядом с прежним `window.json`.
    pub fn save(&self) {
        let Some(path) = config_path() else { return };

        if let Some(dir) = path.parent()
            && let Err(err) = std::fs::create_dir_all(dir)
        {
            eprintln!("не удалось создать папку настроек: {err}");
            return;
        }

        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(err) = std::fs::write(&path, json) {
                    eprintln!("не удалось сохранить настройки: {err}");
                }
            }
            Err(err) => eprintln!("не удалось собрать настройки: {err}"),
        }
    }

    /// Позиция окна в виде `[x, y]`, если сохранена полностью.
    pub fn position(&self) -> Option<[f32; 2]> {
        Some([self.x?, self.y?])
    }

    /// Создаёт токен и порт API при первом запуске или после обновления.
    pub fn ensure_api(&mut self) {
        let mut changed = false;

        if self
            .api_token
            .as_deref()
            .is_none_or(|token| token.trim().is_empty())
        {
            self.api_token = Some(format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            ));
            changed = true;
        }
        if self.api_port.is_none() {
            self.api_port = Some(DEFAULT_API_PORT);
            changed = true;
        }

        if changed {
            self.save();
        }
    }

    /// Читает `config.json` напрямую — так адаптер видит актуальный токен и порт.
    /// Старый `window.json` для этого не подходит: там нет API-настроек.
    pub fn load_api() -> Result<Self, String> {
        let path = config_path().ok_or_else(|| "переменная APPDATA не задана".to_owned())?;
        let text = std::fs::read_to_string(&path)
            .map_err(|err| format!("не удалось прочитать {}: {err}", path.display()))?;
        serde_json::from_str::<Self>(&text).map_err(|err| format!("битый конфиг: {err}"))
    }

    /// Отбрасывает явно битые координаты города, чтобы виджет не остался без погоды.
    fn sanitized(mut self) -> Self {
        let city_ok = !self.city.trim().is_empty();
        let latitude_ok = self.latitude.is_finite() && (-90.0..=90.0).contains(&self.latitude);
        let longitude_ok = self.longitude.is_finite() && (-180.0..=180.0).contains(&self.longitude);

        if !city_ok || !latitude_ok || !longitude_ok {
            self.city = default_city();
            self.latitude = default_latitude();
            self.longitude = default_longitude();
        }

        self
    }
}

fn default_true() -> bool {
    true
}

fn default_city() -> String {
    DEFAULT_CITY.to_owned()
}

fn default_latitude() -> f64 {
    DEFAULT_LATITUDE
}

fn default_longitude() -> f64 {
    DEFAULT_LONGITUDE
}

pub fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
    let dir = base.join("AgenaHub");
    migrate_legacy_dir(&base, &dir);
    Some(dir)
}

/// Прежнее имя папки данных — до AgenaHub.
const LEGACY_DIR: &str = "weather-widget";
/// Файлы, которые переносим при первом запуске под новым именем.
const LEGACY_FILES: [&str; 4] = ["config.json", "tasks.json", "history.jsonl", "window.json"];

/// Один раз при старте переносит данные из `%APPDATA%\weather-widget`.
///
/// Копируем, а не перемещаем: если что-то пойдёт не так, старая папка останется
/// нетронутой. Срабатывает только когда новой папки ещё нет.
fn migrate_legacy_dir(base: &Path, dir: &Path) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if dir.exists() {
            return;
        }
        let old = base.join(LEGACY_DIR);
        if !old.is_dir() {
            return;
        }
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        for name in LEGACY_FILES {
            let from = old.join(name);
            if from.is_file() {
                let _ = std::fs::copy(&from, dir.join(name));
            }
        }
    });
}

fn config_path() -> Option<PathBuf> {
    Some(data_dir()?.join("config.json"))
}

/// Сначала текущий файл, затем старый — чтобы не потерять позицию окна.
fn config_paths() -> Vec<PathBuf> {
    let Some(dir) = data_dir() else {
        return Vec::new();
    };
    vec![dir.join("config.json"), dir.join("window.json")]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Разбор строки так же, как это делает `Config::load`.
    fn parse(text: &str) -> Config {
        serde_json::from_str::<Config>(text)
            .expect("json")
            .sanitized()
    }

    #[test]
    fn defaults_when_empty() {
        let config = parse("{}");
        assert_eq!(config.city, DEFAULT_CITY);
        assert_eq!(config.latitude, DEFAULT_LATITUDE);
        assert_eq!(config.longitude, DEFAULT_LONGITUDE);
        assert_eq!(config.position(), None);
    }

    #[test]
    fn reads_old_position_only_file() {
        let config = parse("{\"x\":1660.0,\"y\":40.0}");
        assert_eq!(config.position(), Some([1660.0, 40.0]));
        assert_eq!(config.city, DEFAULT_CITY);
    }

    #[test]
    fn keeps_valid_city() {
        let config = parse(
            "{\"city\":\"Варшава\",\"latitude\":52.23,\"longitude\":21.01,\"x\":10.0,\"y\":20.0}",
        );
        assert_eq!(config.city, "Варшава");
        assert_eq!(config.latitude, 52.23);
        assert_eq!(config.longitude, 21.01);
        assert_eq!(config.position(), Some([10.0, 20.0]));
    }

    #[test]
    fn repairs_broken_coordinates() {
        let config = parse("{\"city\":\"Город\",\"latitude\":900.0,\"longitude\":0.0}");
        assert_eq!(config.city, DEFAULT_CITY);
        assert_eq!(config.latitude, DEFAULT_LATITUDE);
    }

    #[test]
    fn keeps_calendar_url() {
        let config = parse("{\"calendar_ics_url\":\"https://example.com/basic.ics\"}");
        assert_eq!(
            config.calendar_ics_url.as_deref(),
            Some("https://example.com/basic.ics")
        );
    }

    #[test]
    fn notification_attention_defaults_to_enabled() {
        let config = parse("{}");
        assert!(config.bring_to_front);
        assert!(config.sound_enabled);
    }

    #[test]
    fn notification_attention_can_be_disabled() {
        let config = parse("{\"bring_to_front\":false,\"sound_enabled\":false}");
        assert!(!config.bring_to_front);
        assert!(!config.sound_enabled);
    }
}
