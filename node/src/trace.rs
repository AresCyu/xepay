// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Step trace for finding where the node dies. A crash that aborts the process (a stack overflow,
//! for example) leaves no message about where it happened. With `XEPAY_TRACE` set, the steps of the
//! risky operations are appended to `<datadir>/trace.log`, one line each, and the line is on disk
//! before the next step starts. The last line of the file is where the process was.
//!
//! * `XEPAY_TRACE=save`       the steps of `save_chain` and of the mining loop
//! * `XEPAY_TRACE=save,mine`  several topics
//! * `XEPAY_TRACE=all`        every topic
//!
//! Off by default. It costs one `OnceLock` read per call when it is off.

use std::io::Write;
use std::sync::OnceLock;

static TOPICS: OnceLock<Vec<String>> = OnceLock::new();

/// The topics of a `XEPAY_TRACE` value.
pub fn parse_topics(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

fn topics() -> &'static Vec<String> {
    TOPICS.get_or_init(|| {
        std::env::var("XEPAY_TRACE")
            .map(|v| parse_topics(&v))
            .unwrap_or_default()
    })
}

/// Is this topic traced?
pub fn enabled(topic: &str) -> bool {
    topics().iter().any(|t| t == "all" || t == topic)
}

/// One line of the trace file: time, thread, topic, text. Control characters are removed.
pub fn format_line(millis: u128, thread: &str, topic: &str, text: &str) -> String {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("{} [{}] {} {}\n", millis, thread, topic, clean)
}

/// Record a step, if the topic is traced.
pub fn step(topic: &str, text: &str) {
    if !enabled(topic) {
        return;
    }
    let thread = std::thread::current();
    let line = format_line(
        crate::utils::now_millis(),
        thread.name().unwrap_or("unnamed"),
        topic,
        text,
    );
    let _ = crate::datadir::ensure_dirs();
    let path = crate::datadir::datadir().join("trace.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(line.as_bytes());
        let _ = f.sync_data();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_are_read() {
        assert_eq!(parse_topics("save, MINE ,,"), vec!["save", "mine"]);
        assert!(parse_topics("").is_empty());
    }

    #[test]
    fn a_line_is_one_line() {
        let line = format_line(5, "rpc-conn", "save", "a\nb\r");
        assert_eq!(line, "5 [rpc-conn] save a b \n");
    }
}
