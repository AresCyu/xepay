// Copyright (c) 2026 Aldianokto
// Distributed under the Apache License, see the accompanying
// file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

//! Reading lines from a byte stream with a hard limit.
//!
//! Stratum is one JSON object per line. The peer is untrusted, so a line may not grow without
//! bound: past `max` bytes without a newline the connection is dropped. The buffer only keeps
//! bytes, so reading from a socket with a timeout or inside `select!` loses nothing.

/// Why a line could not be returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineError {
    /// A line (or the start of one) is longer than the limit.
    TooLong,
    /// The line is not valid UTF-8.
    NotUtf8,
}

/// Collects bytes and hands out complete lines.
pub struct LineBuffer {
    buf: Vec<u8>,
    max: usize,
}

impl LineBuffer {
    pub fn new(max: usize) -> Self {
        LineBuffer {
            buf: Vec::new(),
            max,
        }
    }

    /// Add bytes that were read from the stream.
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Bytes waiting for a newline.
    pub fn pending(&self) -> usize {
        self.buf.len()
    }

    /// The next complete line without its line ending, `Ok(None)` when more bytes are needed.
    pub fn next_line(&mut self) -> Result<Option<String>, LineError> {
        let pos = match self.buf.iter().position(|&b| b == b'\n') {
            Some(p) => p,
            None => {
                return if self.buf.len() > self.max {
                    Err(LineError::TooLong)
                } else {
                    Ok(None)
                };
            }
        };
        let rest = self.buf.split_off(pos + 1);
        let mut line = std::mem::replace(&mut self.buf, rest);
        line.pop(); // the newline
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.len() > self.max {
            return Err(LineError::TooLong);
        }
        String::from_utf8(line)
            .map(Some)
            .map_err(|_| LineError::NotUtf8)
    }
}
