// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Leveled, structured logging for the node.
//!
//! A line has a time, a level, a target (the part of the node, for example `p2p`), a message and
//! optional `key=value` fields:
//!
//! ```text
//! 2026-12-13T10:15:02Z INFO  p2p block connected height=120 hash=00000a.. peer=3
//! ```
//!
//! With `XEPAY_LOG_FORMAT=json` the same line is one JSON object per line, which log tools read
//! without a parser:
//!
//! ```text
//! {"time":"2026-12-13T10:15:02Z","level":"info","target":"p2p","msg":"block connected","height":"120"}
//! ```
//!
//! * `XEPAY_LOG=error|warn|info|debug|trace|off` selects the level (default `info`).
//! * `XEPAY_LOG_FORMAT=text|json` selects the format (default `text`).
//! * `error` and `warn` go to stderr, the other levels to stdout, like the `println!` and
//!   `eprintln!` calls that the node used before. `xepayd -daemon` sends both to `debug.log`.
//!
//! Logging never changes what the node does and never fails: a line that cannot be written is
//! dropped. Do not put secrets (private keys, RPC passwords, wallet passwords) in a log field.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
            Level::Trace => "trace",
        }
    }
}

/// 0 = off, otherwise the highest `Level` that is written.
static MAX_LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
/// 0 = text, 1 = json.
static FORMAT: AtomicU8 = AtomicU8::new(0);

/// Read a level name. `off` gives `Some(None)`, an unknown word gives `None`.
pub fn parse_level(text: &str) -> Option<Option<Level>> {
    match text.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => Some(None),
        "error" => Some(Some(Level::Error)),
        "warn" | "warning" => Some(Some(Level::Warn)),
        "info" => Some(Some(Level::Info)),
        "debug" => Some(Some(Level::Debug)),
        "trace" => Some(Some(Level::Trace)),
        _ => None,
    }
}

/// Set the highest level that is written (`None` switches logging off).
pub fn set_max_level(level: Option<Level>) {
    MAX_LEVEL.store(level.map(|l| l as u8).unwrap_or(0), Ordering::Relaxed);
}

/// Choose JSON (`true`) or text (`false`) lines.
pub fn set_json(json: bool) {
    FORMAT.store(u8::from(json), Ordering::Relaxed);
}

/// Read `XEPAY_LOG` and `XEPAY_LOG_FORMAT`. A value that is not understood is ignored (and the
/// default stays), so a typo cannot stop the node. Returns a warning text for such a value.
pub fn init_from_env() -> Vec<String> {
    let mut problems = Vec::new();
    if let Ok(value) = std::env::var("XEPAY_LOG") {
        match parse_level(&value) {
            Some(level) => set_max_level(level),
            None => problems.push(format!("XEPAY_LOG={:?} is not a level, using info", value)),
        }
    }
    if let Ok(value) = std::env::var("XEPAY_LOG_FORMAT") {
        match value.trim().to_ascii_lowercase().as_str() {
            "json" => set_json(true),
            "text" => set_json(false),
            _ => problems.push(format!(
                "XEPAY_LOG_FORMAT={:?} is not text or json, using text",
                value
            )),
        }
    }
    problems
}

/// Would a line of this level be written?
pub fn enabled(level: Level) -> bool {
    (level as u8) <= MAX_LEVEL.load(Ordering::Relaxed)
}

/// One finished line (without the final newline). Pure, so it can be tested.
pub fn format_line(
    time_ms: u128,
    level: Level,
    target: &str,
    msg: &str,
    fields: &[(&str, String)],
    json: bool,
) -> String {
    let time = iso_time(time_ms);
    if json {
        let mut map = serde_json::Map::new();
        map.insert("time".into(), serde_json::Value::String(time));
        map.insert(
            "level".into(),
            serde_json::Value::String(level.name().into()),
        );
        map.insert("target".into(), serde_json::Value::String(target.into()));
        map.insert("msg".into(), serde_json::Value::String(msg.into()));
        for (k, v) in fields {
            // A field cannot replace the four fixed keys.
            if !matches!(*k, "time" | "level" | "target" | "msg") {
                map.insert((*k).to_string(), serde_json::Value::String(v.clone()));
            }
        }
        return serde_json::Value::Object(map).to_string();
    }
    let mut line = format!(
        "{} {:<5} {} {}",
        time,
        level.name().to_ascii_uppercase(),
        target,
        one_line(msg)
    );
    for (k, v) in fields {
        line.push(' ');
        line.push_str(k);
        line.push('=');
        if v.is_empty() || v.chars().any(|c| c.is_whitespace() || c == '"' || c == '=') {
            line.push_str(&format!("{:?}", one_line(v)));
        } else {
            line.push_str(v);
        }
    }
    line
}

/// Text lines are one line each: a newline in a message or a value (for example from a peer) would
/// otherwise let a remote party forge extra log lines.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn iso_time(time_ms: u128) -> String {
    let text = crate::utils::format_datetime(time_ms);
    // "YYYY-MM-DD HH:MM:SS" -> "YYYY-MM-DDTHH:MM:SSZ"
    format!("{}Z", text.replacen(' ', "T", 1))
}

/// Write one line if `level` is enabled.
pub fn log(level: Level, target: &str, msg: &str, fields: &[(&str, String)]) {
    if !enabled(level) {
        return;
    }
    let json = FORMAT.load(Ordering::Relaxed) == 1;
    let line = format_line(crate::utils::now_millis(), level, target, msg, fields, json);
    if level <= Level::Warn {
        eprintln!("{}", line);
    } else {
        println!("{}", line);
    }
}

pub fn error(target: &str, msg: &str, fields: &[(&str, String)]) {
    log(Level::Error, target, msg, fields);
}
pub fn warn(target: &str, msg: &str, fields: &[(&str, String)]) {
    log(Level::Warn, target, msg, fields);
}
pub fn info(target: &str, msg: &str, fields: &[(&str, String)]) {
    log(Level::Info, target, msg, fields);
}
pub fn debug(target: &str, msg: &str, fields: &[(&str, String)]) {
    log(Level::Debug, target, msg, fields);
}
pub fn trace(target: &str, msg: &str, fields: &[(&str, String)]) {
    log(Level::Trace, target, msg, fields);
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-13 10:15:02 UTC
    const T: u128 = 1_797_156_902_000;

    #[test]
    fn levels_are_read_case_insensitively() {
        assert_eq!(parse_level("INFO"), Some(Some(Level::Info)));
        assert_eq!(parse_level(" Warning "), Some(Some(Level::Warn)));
        assert_eq!(parse_level("off"), Some(None));
        assert_eq!(parse_level("loud"), None);
    }

    #[test]
    fn levels_are_ordered_from_quiet_to_loud() {
        assert!(Level::Error < Level::Warn && Level::Warn < Level::Info);
        assert!(Level::Info < Level::Debug && Level::Debug < Level::Trace);
    }

    #[test]
    fn a_text_line_has_time_level_target_message_and_fields() {
        let line = format_line(
            T,
            Level::Info,
            "p2p",
            "block connected",
            &[("height", "120".into())],
            false,
        );
        assert!(line.starts_with("2026-12-13T"), "{}", line);
        assert!(
            line.contains(" INFO  p2p block connected height=120"),
            "{}",
            line
        );
        assert!(line.contains('Z'));
    }

    #[test]
    fn a_value_with_spaces_is_quoted() {
        let line = format_line(
            T,
            Level::Warn,
            "rpc",
            "bad call",
            &[("why", "no such method".into())],
            false,
        );
        assert!(line.ends_with("why=\"no such method\""), "{}", line);
    }

    #[test]
    fn a_newline_from_a_peer_cannot_forge_a_second_line() {
        let line = format_line(
            T,
            Level::Info,
            "p2p",
            "user agent",
            &[("agent", "evil\n2026-01-01T00:00:00Z ERROR p2p fake".into())],
            false,
        );
        assert!(!line.contains('\n'));
        let line = format_line(T, Level::Info, "p2p", "a\nb", &[], false);
        assert!(!line.contains('\n'));
    }

    #[test]
    fn a_json_line_is_one_valid_object() {
        let line = format_line(
            T,
            Level::Debug,
            "node",
            "hello \"world\"",
            &[("n", "1".into())],
            true,
        );
        assert!(!line.contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).expect("valid json");
        assert_eq!(v["level"], "debug");
        assert_eq!(v["target"], "node");
        assert_eq!(v["msg"], "hello \"world\"");
        assert_eq!(v["n"], "1");
    }

    #[test]
    fn a_field_cannot_overwrite_the_fixed_json_keys() {
        let line = format_line(
            T,
            Level::Info,
            "p2p",
            "real",
            &[("msg", "fake".into()), ("level", "error".into())],
            true,
        );
        let v: serde_json::Value = serde_json::from_str(&line).expect("valid json");
        assert_eq!(v["msg"], "real");
        assert_eq!(v["level"], "info");
    }

    #[test]
    fn the_filter_follows_the_chosen_level() {
        // The level is process-wide, so this test restores it at the end.
        set_max_level(Some(Level::Warn));
        assert!(enabled(Level::Error) && enabled(Level::Warn));
        assert!(!enabled(Level::Info) && !enabled(Level::Trace));
        set_max_level(None);
        assert!(!enabled(Level::Error));
        set_max_level(Some(Level::Info));
        assert!(enabled(Level::Info) && !enabled(Level::Debug));
    }
}
