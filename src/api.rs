//! Локальный HTTP API: агенты добавляют задачи и уведомления через него.
//!
//! Слушаем только loopback и требуем токен из `config.json`, чтобы чужие
//! процессы не могли писать в виджет.

use crate::history;
use crate::state::{self, SharedState};
use eframe::egui;
use serde_json::{Value, json};
use std::io::{Cursor, Read};
use tiny_http::{Header, Request, Response, Server, StatusCode};

type ApiResponse = Response<Cursor<Vec<u8>>>;

/// Сколько соседних портов перебирать, если основной занят.
const PORT_ATTEMPTS: u16 = 16;
/// Больше тела запроса всё равно не нужно.
const MAX_BODY_BYTES: u64 = 64 * 1024;

/// Запускает сервер в фоновом потоке. Возвращает фактический порт.
pub fn spawn(
    ctx: egui::Context,
    shared: SharedState,
    token: String,
    preferred_port: u16,
) -> Result<u16, String> {
    let (server, port) = bind(preferred_port)?;

    std::thread::spawn(move || {
        for mut request in server.incoming_requests() {
            let response = handle(&mut request, &shared, &token);
            if let Err(err) = request.respond(response) {
                eprintln!("api: не удалось ответить: {err}");
            }
            // Запрос от агента — повод перерисовать список.
            ctx.request_repaint();
        }
    });

    Ok(port)
}

fn bind(preferred_port: u16) -> Result<(Server, u16), String> {
    let mut last_error = String::new();

    for offset in 0..PORT_ATTEMPTS {
        let port = preferred_port.saturating_add(offset);
        match Server::http(("127.0.0.1", port)) {
            Ok(server) => return Ok((server, port)),
            Err(err) => last_error = err.to_string(),
        }
    }

    Err(format!(
        "не удалось занять порт {preferred_port}..{}: {last_error}",
        preferred_port.saturating_add(PORT_ATTEMPTS - 1)
    ))
}

fn handle(request: &mut Request, shared: &SharedState, token: &str) -> ApiResponse {
    let method = request.method().as_str().to_ascii_uppercase();
    let url = request.url().to_owned();
    let path = url.split('?').next().unwrap_or("").to_owned();

    if !authorized(request, token) {
        return json_response(401, json!({"error": "нужен заголовок Authorization: Bearer <token>"}));
    }

    // Тело читаем только там, где оно ожидается.
    let body = if method == "POST" || method == "PATCH" {
        read_body(request)
    } else {
        String::new()
    };

    match (method.as_str(), path.as_str()) {
        ("GET", "/api") => json_response(200, description()),

        ("GET", "/api/tasks") => json_response(200, json!({"tasks": state::list_tasks(shared)})),
        ("POST", "/api/tasks") => match parse_body(&body) {
            Ok(value) => {
                let title = value
                    .get("title")
                    .or_else(|| value.get("text"))
                    .and_then(Value::as_str)
                    .map(str::trim);
                let description = value
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::trim);
                match title {
                    Some(title) if !title.is_empty() => {
                        let task = state::add_task(shared, title.to_owned(), description.map(str::to_owned));
                        json_response(201, serde_json::to_value(task).unwrap_or_default())
                    }
                    _ => json_response(400, json!({"error": "поле title (или text) обязательно и не должно быть пустым"})),
                }
            }
            Err(err) => json_response(400, json!({"error": err})),
        },

        ("PATCH", p) if p.starts_with("/api/tasks/") => {
            let id = &p["/api/tasks/".len()..];
            let done = match parse_body(&body) {
                Ok(value) => value.get("done").and_then(Value::as_bool),
                Err(err) => return json_response(400, json!({"error": err})),
            };
            let Some(done) = done else {
                return json_response(400, json!({"error": "поле done обязательно (true/false)"}));
            };

            if state::set_task_done(shared, id, done) {
                json_response(200, json!({"ok": true}))
            } else {
                json_response(404, json!({"error": "задача не найдена"}))
            }
        }
        ("DELETE", p) if p.starts_with("/api/tasks/") => {
            let id = &p["/api/tasks/".len()..];
            if state::delete_task(shared, id) {
                json_response(200, json!({"ok": true}))
            } else {
                json_response(404, json!({"error": "задача не найдена"}))
            }
        }

        ("GET", "/api/notifications") => {
            json_response(200, json!({"notifications": state::list_notifications(shared)}))
        }
        ("POST", "/api/notifications") => match parse_body(&body) {
            Ok(value) => {
                let text = value
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or_default();
                if text.is_empty() {
                    return json_response(
                        400,
                        json!({"error": "поле text обязательно и не должно быть пустым"}),
                    );
                }

                let ttl = value.get("ttl_seconds").and_then(Value::as_u64);
                let notification = state::add_notification(shared, text.to_owned(), ttl);
                json_response(201, serde_json::to_value(notification).unwrap_or_default())
            }
            Err(err) => json_response(400, json!({"error": err})),
        },
        ("DELETE", p) if p.starts_with("/api/notifications/") => {
            let id = &p["/api/notifications/".len()..];
            if state::delete_notification(shared, id) {
                json_response(200, json!({"ok": true}))
            } else {
                json_response(404, json!({"error": "уведомление не найдено"}))
            }
        }

        ("GET", "/api/history") => {
            let limit = query_param(&url, "limit")
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|limit| *limit > 0);
            json_response(200, json!({"history": history::list(limit)}))
        }

        _ => json_response(404, json!({"error": "неизвестный эндпоинт"})),
    }
}

fn authorized(request: &Request, token: &str) -> bool {
    let expected = format!("Bearer {token}");
    request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Authorization"))
        .is_some_and(|header| header.value.as_str() == expected)
}

/// Значение query-параметра из URL (без URL-декодирования — нам нужны числа).
fn query_param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (key == name).then(|| value.to_owned())
    })
}

fn read_body(request: &mut Request) -> String {
    let mut body = String::new();
    if let Err(err) = request
        .as_reader()
        .take(MAX_BODY_BYTES)
        .read_to_string(&mut body)
    {
        eprintln!("api: не удалось прочитать тело: {err}");
    }
    body
}

fn parse_body(body: &str) -> Result<Value, String> {
    if body.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(body).map_err(|err| format!("битый JSON: {err}"))
}

fn json_response(status: u16, value: Value) -> ApiResponse {
    let body = value.to_string();
    let content_type =
        Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..])
            .expect("валидный заголовок");
    let no_store = Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..])
        .expect("валидный заголовок");

    Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(content_type)
        .with_header(no_store)
}

/// Машиночитаемое описание возможностей: агент без MCP может спросить его сам.
fn description() -> Value {
    json!({
        "name": "AgenaHub",
        "description": "Хаб взаимодействия «агент → человек»: задачи, уведомления и события календаря на рабочем столе.",
        "auth": {
            "type": "bearer",
            "header": "Authorization",
            "value_prefix": "Bearer ",
            "token_file": "%APPDATA%\\AgenaHub\\config.json",
            "token_field": "api_token",
        },
        "port_field": "api_port",
        "endpoints": [
            {
                "method": "POST",
                "path": "/api/tasks",
                "description": "Добавить задачу. `title` до 128 символов, `description` — необязательное подробное описание (показывается по клику). Старое поле `text` принимается как алиас `title`.",
                "body": {"title": "Проверить логи", "description": "Посмотреть ошибки за ночь"},
                "response": {"id": "…", "title": "…", "description": "…", "done": false, "created_at": 0}
            },
            {
                "method": "GET",
                "path": "/api/tasks",
                "description": "Список задач.",
                "response": {"tasks": []}
            },
            {
                "method": "PATCH",
                "path": "/api/tasks/{id}",
                "description": "Отметить задачу выполненной или вернуть в работу. Выполненная задача видна до конца суток, потом исчезает.",
                "body": {"done": true},
                "response": {"ok": true}
            },
            {
                "method": "DELETE",
                "path": "/api/tasks/{id}",
                "description": "Удалить задачу.",
                "response": {"ok": true}
            },
            {
                "method": "POST",
                "path": "/api/notifications",
                "description": "Показать уведомление. Без ttl_seconds висит до закрытия.",
                "body": {"text": "Сборка готова", "ttl_seconds": 300},
                "response": {"id": "…", "text": "…", "created_at": 0, "expires_at": 0}
            },
            {
                "method": "GET",
                "path": "/api/notifications",
                "description": "Список уведомлений.",
                "response": {"notifications": []}
            },
            {
                "method": "DELETE",
                "path": "/api/notifications/{id}",
                "description": "Убрать уведомление.",
                "response": {"ok": true}
            },
            {
                "method": "GET",
                "path": "/api/history",
                "description": "Журнал событий: последние 2000 записей (задачи и уведомления). Необязательный ?limit=N — только последние N.",
                "response": {"history": []}
            }
        ]
    })
}

/// Markdown-блок для `AGENTS.md` — чтобы агент без MCP знал, что делать.
pub fn agent_help() -> String {
    let port = crate::config::Config::load()
        .api_port
        .unwrap_or(crate::config::DEFAULT_API_PORT);

    format!(
        r#"### AgenaHub: мост «агент → человек»

Локальный API: `http://127.0.0.1:{port}/api`.

Цикл: агент обнаружил событие → отправил в AgenaHub (`POST /api/tasks` или
`/api/notifications`) → человек увидел его на рабочем столе и отреагировал →
агент прочитал решение через `GET` и продолжил работу.

Токен и фактический порт лежат в `%APPDATA%\AgenaHub\config.json`
(поля `api_token` и `api_port`). Заголовок: `Authorization: Bearer <api_token>`.

Полное описание эндпоинтов: `GET /api` (JSON).
Добавить задачу (`title` до 128 символов, `description` — необязательное подробное
описание, раскрывается по клику; старое поле `text` работает как алиас `title`):

```powershell
$cfg = Get-Content "$env:APPDATA\AgenaHub\config.json" | ConvertFrom-Json
$headers = @{{ Authorization = "Bearer $($cfg.api_token)" }}
$body = [Text.Encoding]::UTF8.GetBytes('{{"title":"Проверить логи","description":"Посмотреть ошибки за ночь"}}')
Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:$($cfg.api_port)/api/tasks" `
  -Headers $headers -ContentType "application/json; charset=utf-8" -Body $body
```

Уведомление с TTL:

```powershell
Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:$($cfg.api_port)/api/notifications" `
  -Headers $headers -ContentType "application/json" -Body '{{"text":"Сборка готова","ttl_seconds":300}}'
```

Обратная связь: `GET /api/tasks` и `GET /api/notifications` (поле `done`),
`GET /api/history` — журнал решений человека.
"#,
        port = port
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_lists_all_endpoints() {
        let value = description();
        let endpoints = value["endpoints"].as_array().expect("endpoints");
        assert!(endpoints.iter().any(|e| e["path"] == "/api/tasks"));
        assert!(endpoints.iter().any(|e| e["path"] == "/api/notifications"));
        assert!(endpoints.iter().any(|e| e["path"] == "/api/history"));
        assert_eq!(endpoints.len(), 8);
    }

    #[test]
    fn query_param_extracts_limit() {
        assert_eq!(query_param("/api/history?limit=50", "limit"), Some("50".to_owned()));
        assert_eq!(query_param("/api/history", "limit"), None);
        assert_eq!(query_param("/api/history?other=1", "limit"), None);
    }

    #[test]
    fn empty_body_is_empty_object() {
        assert_eq!(parse_body("   ").expect("json"), json!({}));
    }

    #[test]
    fn broken_json_is_reported() {
        assert!(parse_body("{").is_err());
    }
}
