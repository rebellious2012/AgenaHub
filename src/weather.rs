//! Клиент Open-Meteo API: текущая погода без ключей и регистрации.

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Weather {
    /// Температура воздуха, °C
    pub temp: f64,
    /// Ощущаемая температура, °C
    pub feels_like: f64,
    /// Код погоды по шкале WMO
    pub code: u32,
    /// Ветер, км/ч
    pub wind_kmh: f64,
    /// Локальное время измерения, ISO-8601
    pub time: String,
}

#[derive(serde::Deserialize)]
struct ApiResponse {
    current: Current,
}

#[derive(serde::Deserialize)]
struct Current {
    temperature_2m: f64,
    apparent_temperature: f64,
    weather_code: u32,
    wind_speed_10m: f64,
    time: String,
}

/// Найденный город из геокодера Open-Meteo.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Place {
    pub name: String,
    /// Регион/область, если известен.
    #[serde(default)]
    pub admin1: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
}

impl Place {
    /// «Дрезденко, Любушское, Польша» — для подсказки и списка.
    pub fn label(&self) -> String {
        let mut parts = vec![self.name.clone()];
        if let Some(region) = self.admin1.as_ref().filter(|r| **r != self.name) {
            parts.push(region.clone());
        }
        if let Some(country) = &self.country {
            parts.push(country.clone());
        }
        parts.join(", ")
    }
}

#[derive(serde::Deserialize)]
struct GeocodeResponse {
    /// Поля нет вовсе, если ничего не нашлось.
    #[serde(default)]
    results: Option<Vec<Place>>,
}

/// Ищет город по названию. Блокирующий вызов — вызывать из отдельного потока.
pub fn geocode(query: &str) -> Result<Vec<Place>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }

    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=ru&format=json",
        url_encode(query)
    );

    let body = get(&url)?;
    let parsed: GeocodeResponse = serde_json::from_str(&body).map_err(|e| format!("json: {e}"))?;
    Ok(parsed.results.unwrap_or_default())
}

/// Запрашивает текущую погоду для координат. Блокирующий вызов — вызывать из отдельного потока.
pub fn fetch(latitude: f64, longitude: f64) -> Result<Weather, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast\
         ?latitude={latitude}&longitude={longitude}\
         &current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m\
         &timezone=auto"
    );

    let body = get(&url)?;
    let parsed: ApiResponse = serde_json::from_str(&body).map_err(|e| format!("json: {e}"))?;
    let c = parsed.current;

    Ok(Weather {
        temp: c.temperature_2m,
        feels_like: c.apparent_temperature,
        code: c.weather_code,
        wind_kmh: c.wind_speed_10m,
        time: c.time,
    })
}

/// GET с таймаутом: сеть никогда не должна подвешивать фоновый поток навсегда.
fn get(url: &str) -> Result<String, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(12)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("сеть: {e}"))?;

    response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("ответ: {e}"))
}

/// Процентное кодирование для параметра URL (пробелы — как `+`).
fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);

    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }

    out
}

/// Код WMO -> (эмодзи, описание по-русски).
pub fn describe(code: u32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", "ясно"),
        1 => ("🌤", "почти ясно"),
        2 => ("⛅", "переменная облачность"),
        3 => ("☁", "пасмурно"),
        45 | 48 => ("🌫", "туман"),
        51 | 53 | 55 => ("🌦", "морось"),
        56 | 57 => ("🌧", "ледяная морось"),
        61 => ("🌦", "небольшой дождь"),
        63 => ("🌧", "дождь"),
        65 => ("🌧", "сильный дождь"),
        66 | 67 => ("🌨", "ледяной дождь"),
        71 => ("🌨", "небольшой снег"),
        73 => ("🌨", "снег"),
        75 => ("❄", "сильный снег"),
        77 => ("❄", "снежная крупа"),
        80 | 81 => ("🌦", "ливень"),
        82 => ("⛈", "сильный ливень"),
        85 | 86 => ("🌨", "снегопад"),
        95 => ("⛈", "гроза"),
        96 | 99 => ("⛈", "гроза с градом"),
        _ => ("•", "нет данных"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_have_description() {
        assert_eq!(describe(0).1, "ясно");
        assert_eq!(describe(3).1, "пасмурно");
        assert_eq!(describe(95).1, "гроза");
    }

    #[test]
    fn unknown_code_does_not_panic() {
        let (icon, text) = describe(4242);
        assert!(!icon.is_empty());
        assert_eq!(text, "нет данных");
    }

    #[test]
    fn url_encodes_cyrillic_and_spaces() {
        assert_eq!(url_encode("Дрезденко"), "%D0%94%D1%80%D0%B5%D0%B7%D0%B4%D0%B5%D0%BD%D0%BA%D0%BE");
        assert_eq!(url_encode("New York"), "New+York");
        assert_eq!(url_encode("a-1_b.c~"), "a-1_b.c~");
    }

    #[test]
    fn place_label_skips_duplicate_region() {
        let place = Place {
            name: "Москва".to_owned(),
            admin1: Some("Москва".to_owned()),
            country: Some("Россия".to_owned()),
            latitude: 55.75,
            longitude: 37.62,
        };
        assert_eq!(place.label(), "Москва, Россия");
    }
}
