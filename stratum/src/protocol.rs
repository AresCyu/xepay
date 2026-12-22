// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! The Stratum messages of XEPAY CHAIN (`docs/STRATUM.md`).
//!
//! One JSON object per line. A request carries `id`, `method` and `params` (an array); a response
//! carries `id`, `result` and `error` (`null` or `[code, message, null]`); a notification is a
//! request with `id` null. Everything here parses untrusted text and never panics.

use serde_json::{json, Value};

/// Longest accepted line (bytes). A real message is far shorter.
pub const MAX_LINE: usize = 4096;
/// Most parameters a request may carry.
pub const MAX_PARAMS: usize = 8;
/// Most characters of a method name or a string id.
pub const MAX_NAME: usize = 64;
/// Most characters of a worker name.
pub const MAX_WORKER: usize = 32;
/// Most characters of an address.
pub const MAX_ADDRESS: usize = 128;

/// Error codes of a response.
pub const ERR_OTHER: i64 = 20;
pub const ERR_STALE: i64 = 21;
pub const ERR_DUPLICATE: i64 = 22;
pub const ERR_LOW_DIFFICULTY: i64 = 23;
pub const ERR_UNAUTHORIZED: i64 = 24;
pub const ERR_NOT_SUBSCRIBED: i64 = 25;

/// A request from the miner.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub id: Value,
    pub method: String,
    pub params: Vec<Value>,
}

/// What a server sends: the answer to a request or a notification.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerMessage {
    Response {
        id: Value,
        result: Value,
        error: Option<(i64, String)>,
    },
    Notify {
        method: String,
        params: Vec<Value>,
    },
}

fn id_is_valid(id: &Value) -> bool {
    match id {
        Value::Null | Value::Number(_) => true,
        Value::String(s) => s.len() <= MAX_NAME,
        _ => false,
    }
}

/// Parse one line from a miner.
pub fn parse_request(line: &str) -> Result<Request, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("bad json: {}", e))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "a message must be a json object".to_string())?;
    let method = obj
        .get("method")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing method".to_string())?;
    if method.is_empty() || method.len() > MAX_NAME {
        return Err("bad method name".to_string());
    }
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    if !id_is_valid(&id) {
        return Err("bad id".to_string());
    }
    let params = match obj.get("params") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err("params must be an array".to_string()),
    };
    if params.len() > MAX_PARAMS {
        return Err("too many params".to_string());
    }
    Ok(Request {
        id,
        method: method.to_string(),
        params,
    })
}

/// Parse one line from a server (used by the miner).
pub fn parse_server_message(line: &str) -> Result<ServerMessage, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("bad json: {}", e))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "a message must be a json object".to_string())?;
    if let Some(method) = obj.get("method").and_then(Value::as_str) {
        let params = match obj.get("params") {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        };
        return Ok(ServerMessage::Notify {
            method: method.to_string(),
            params,
        });
    }
    let id = obj.get("id").cloned().unwrap_or(Value::Null);
    let result = obj.get("result").cloned().unwrap_or(Value::Null);
    let error = match obj.get("error") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let code = items.first().and_then(Value::as_i64).unwrap_or(ERR_OTHER);
            let text = items
                .get(1)
                .and_then(Value::as_str)
                .unwrap_or("error")
                .to_string();
            Some((code, text))
        }
        Some(_) => Some((ERR_OTHER, "error".to_string())),
    };
    Ok(ServerMessage::Response { id, result, error })
}

/// A successful response, as one line (with the newline).
pub fn response_ok(id: &Value, result: Value) -> String {
    format!("{}\n", json!({ "id": id, "result": result, "error": null }))
}

/// A failed response, as one line (with the newline).
pub fn response_err(id: &Value, code: i64, message: &str) -> String {
    let short: String = message.chars().take(120).collect();
    format!(
        "{}\n",
        json!({ "id": id, "result": null, "error": [code, short, null] })
    )
}

/// A notification, as one line (with the newline).
pub fn notification(method: &str, params: Vec<Value>) -> String {
    format!(
        "{}\n",
        json!({ "id": null, "method": method, "params": params })
    )
}

/// A request from the miner, as one line (with the newline).
pub fn request_line(id: u64, method: &str, params: Vec<Value>) -> String {
    format!(
        "{}\n",
        json!({ "id": id, "method": method, "params": params })
    )
}

/// Split `address.worker` into its two parts. The worker is optional (`default`). `None` when the
/// address is empty or too long, or the worker name has a character other than a letter, a
/// digit, `-` or `_`.
pub fn split_user(user: &str) -> Option<(String, String)> {
    let (address, worker) = match user.split_once('.') {
        Some((a, w)) => (a, w),
        None => (user, "default"),
    };
    if address.is_empty() || address.len() > MAX_ADDRESS {
        return None;
    }
    if !address.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    if worker.is_empty() || worker.len() > MAX_WORKER {
        return None;
    }
    if !worker
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some((address.to_string(), worker.to_string()))
}

/// A nonce on the wire: exactly 16 hex characters (the `u64`, big-endian).
pub fn parse_nonce(text: &str) -> Option<u64> {
    if text.len() != 16 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(text, 16).ok()
}

/// The inverse of `parse_nonce`.
pub fn format_nonce(nonce: u64) -> String {
    format!("{:016x}", nonce)
}

/// Extranonce on the wire: exactly 4 hex characters.
pub fn parse_extranonce(text: &str) -> Option<u16> {
    if text.len() != 4 || !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(text, 16).ok()
}

pub fn format_extranonce(value: u16) -> String {
    format!("{:04x}", value)
}
