//! MCP-адаптер (stdio): инструменты для агентов поверх того же HTTP API.
//!
//! Запуск: `agena-hub.exe --mcp`. Токен и порт берутся из `config.json`,
//! поэтому в конфиге агента секретов нет.

use crate::config;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::time::Duration;

const PROTOCOL_VERSION: &str = "2025-06-18";

/// Читает JSON-RPC построчно из stdin и отвечает в stdout.
pub fn run() -> Result<(), String> {
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let line = line.map_err(|err| format!("stdin: {err}"))?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(err) => {
                eprintln!("mcp: битый JSON: {err}");
                continue;
            }
        };

        if let Some(response) = handle(&request) {
            let text = serde_json::to_string(&response).map_err(|err| format!("json: {err}"))?;
            writeln!(stdout, "{text}").map_err(|err| format!("stdout: {err}"))?;
            stdout.flush().map_err(|err| format!("stdout: {err}"))?;
        }
    }

    Ok(())
}

fn handle(request: &Value) -> Option<Value> {
    let id = request.get("id").cloned();
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");

    match method {
        "initialize" => Some(success(
            id,
            json!({
                "protocolVersion": request
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or(PROTOCOL_VERSION),
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {
                    "name": "AgenaHub",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        )),
        // Уведомления клиента (без id) ответа не требуют.
        "notifications/initialized" | "notifications/cancelled" => None,
        "ping" => Some(success(id, json!({}))),
        "tools/list" => Some(success(id, json!({"tools": tools()}))),
        "tools/call" => Some(call_tool(id, request)),
        other => {
            if id.is_some() {
                Some(failure(
                    id,
                    -32601,
                    format!("неизвестный метод: {other}"),
                ))
            } else {
                None
            }
        }
    }
}

fn tools() -> Value {
    json!([
        {
            "name": "add_task",
            "description": "Добавить задачу. `title` — короткий заголовок до 128 символов, `description` — необязательное подробное описание (раскрывается по клику). Поле `text` поддерживается как алиас `title`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": {"type": "string", "description": "Короткий заголовок задачи (до 128 символов)"},
                    "text": {"type": "string", "description": "Алиас title для обратной совместимости"},
                    "description": {"type": "string", "description": "Необязательное подробное описание"}
                },
                "anyOf": [{"required": ["title"]}, {"required": ["text"]}],
                "additionalProperties": false
            }
        },
        {
            "name": "list_tasks",
            "description": "Показать текущие задачи виджета.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "complete_task",
            "description": "Отметить задачу выполненной по её id.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "id задачи"}},
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "delete_task",
            "description": "Удалить задачу по её id.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "id задачи"}},
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "add_notification",
            "description": "Показать уведомление в виджете. Без ttl_seconds оно висит до закрытия.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "Текст уведомления"},
                    "ttl_seconds": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Через сколько секунд убрать уведомление"
                    }
                },
                "required": ["text"],
                "additionalProperties": false
            }
        },
        {
            "name": "dismiss_notification",
            "description": "Убрать уведомление по его id.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "description": "id уведомления"}},
                "required": ["id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_history",
            "description": "Журнал событий виджета: последние 2000 записей о задачах и уведомлениях.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Сколько последних записей вернуть"
                    }
                },
                "additionalProperties": false
            }
        }
    ])
}

fn call_tool(id: Option<Value>, request: &Value) -> Value {
    let name = request
        .pointer("/params/name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let args = request
        .pointer("/params/arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match dispatch(name, &args) {
        Ok(text) => success(
            id,
            json!({
                "content": [{"type": "text", "text": text}],
                "isError": false
            }),
        ),
        Err(err) => success(
            id,
            json!({
                "content": [{"type": "text", "text": format!("ошибка: {err}")}],
                "isError": true
            }),
        ),
    }
}

fn dispatch(name: &str, args: &Value) -> Result<String, String> {
    match name {
        "add_task" => {
            let title = args
                .get("title")
                .or_else(|| args.get("text"))
                .and_then(Value::as_str)
                .ok_or_else(|| "нужно поле title (или text)".to_owned())?;
            let mut body = json!({"title": title});
            if let Some(description) = args.get("description").and_then(Value::as_str) {
                body["description"] = json!(description);
            }
            let task = api("POST", "/api/tasks", Some(body))?;
            Ok(format!(
                "Задача добавлена, id={}",
                task.get("id").and_then(Value::as_str).unwrap_or("?")
            ))
        }
        "list_tasks" => {
            let tasks = api("GET", "/api/tasks", None)?;
            Ok(serde_json::to_string_pretty(&tasks).unwrap_or_else(|_| tasks.to_string()))
        }
        "complete_task" => {
            let id = arg_id(args)?;
            api(
                "PATCH",
                &format!("/api/tasks/{id}"),
                Some(json!({"done": true})),
            )?;
            Ok(format!("Задача {id} отмечена выполненной"))
        }
        "delete_task" => {
            let id = arg_id(args)?;
            api("DELETE", &format!("/api/tasks/{id}"), None)?;
            Ok(format!("Задача {id} удалена"))
        }
        "add_notification" => {
            let text = arg_text(args)?;
            let body = match args.get("ttl_seconds").and_then(Value::as_u64) {
                Some(ttl) => json!({"text": text, "ttl_seconds": ttl}),
                None => json!({"text": text}),
            };
            let note = api("POST", "/api/notifications", Some(body))?;
            Ok(format!(
                "Уведомление добавлено, id={}",
                note.get("id").and_then(Value::as_str).unwrap_or("?")
            ))
        }
        "dismiss_notification" => {
            let id = arg_id(args)?;
            api("DELETE", &format!("/api/notifications/{id}"), None)?;
            Ok(format!("Уведомление {id} убрано"))
        }
        "list_history" => {
            let path = match args.get("limit").and_then(Value::as_u64) {
                Some(limit) => format!("/api/history?limit={limit}"),
                None => "/api/history".to_owned(),
            };
            let history = api("GET", &path, None)?;
            Ok(serde_json::to_string_pretty(&history).unwrap_or_else(|_| history.to_string()))
        }
        other => Err(format!("неизвестный инструмент: {other}")),
    }
}

fn arg_text(args: &Value) -> Result<String, String> {
    args.get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "нужен непустой параметр text".to_owned())
}

fn arg_id(args: &Value) -> Result<String, String> {
    args.get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "нужен параметр id".to_owned())
}

/// Один запрос к локальному API виджета.
fn api(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let config = config::Config::load_api()?;
    let token = config
        .api_token
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| {
            "в config.json нет api_token — запустите виджет хотя бы один раз".to_owned()
        })?;
    let port = config.api_port.unwrap_or(config::DEFAULT_API_PORT);
    let url = format!("http://127.0.0.1:{port}{path}");
    let auth = format!("Bearer {token}");

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let result = match method {
        "GET" => agent.get(&url).header("Authorization", &auth).call(),
        "POST" => agent
            .post(&url)
            .header("Authorization", &auth)
            .send_json(body.unwrap_or_else(|| json!({}))),
        "PATCH" => agent
            .patch(&url)
            .header("Authorization", &auth)
            .send_json(body.unwrap_or_else(|| json!({}))),
        "DELETE" => agent.delete(&url).header("Authorization", &auth).call(),
        other => return Err(format!("неизвестный HTTP-метод: {other}")),
    };

    let mut response = result.map_err(|err| {
        format!("виджет не отвечает ({url}): {err}. Он запущен?")
    })?;

    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("ответ: {err}"))?;

    serde_json::from_str(&text).map_err(|err| format!("не JSON от виджета: {err}: {text}"))
}

fn success(id: Option<Value>, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "result": result
    })
}

fn failure(id: Option<Value>, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(Value::Null),
        "error": {"code": code, "message": message}
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_echoes_protocol_version() {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"protocolVersion": "2025-03-26"}
        });
        let response = handle(&request).expect("response");
        assert_eq!(response["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(response["id"], 1);
    }

    #[test]
    fn tools_list_has_all_tools() {
        let request = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
        let response = handle(&request).expect("response");
        let tools = response["result"]["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 7);
        assert!(tools.iter().any(|tool| tool["name"] == "list_history"));
    }

    #[test]
    fn unknown_method_returns_error() {
        let request = json!({"jsonrpc": "2.0", "id": 3, "method": "nope"});
        let response = handle(&request).expect("response");
        assert_eq!(response["error"]["code"], -32601);
    }

    #[test]
    fn notifications_get_no_response() {
        let request = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert!(handle(&request).is_none());
    }
}
