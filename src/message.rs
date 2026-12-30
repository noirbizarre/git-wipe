//! Keep diagnostic values identifiable until terminal rendering, without coloring JSON or errors.

use std::fmt;
use std::ops::{Deref, Range};

/// Plain text plus the value spans that the terminal should highlight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    plain: String,
    values: Vec<(Range<usize>, ValueColor)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueColor {
    Cyan,
    Yellow,
}

impl Message {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            plain: text.into(),
            values: Vec::new(),
        }
    }

    pub fn text(mut self, text: impl fmt::Display) -> Self {
        use fmt::Write;
        write!(self.plain, "{text}").expect("writing to a String cannot fail");
        self
    }

    pub fn value(mut self, value: impl fmt::Display) -> Self {
        // String slices use byte offsets, including when a branch or path contains Unicode.
        let start = self.plain.len();
        self = self.text(value);
        self.values
            .push((start..self.plain.len(), ValueColor::Cyan));
        self
    }

    pub fn yellow_value(mut self, value: impl fmt::Display) -> Self {
        let start = self.plain.len();
        self = self.text(value);
        self.values
            .push((start..self.plain.len(), ValueColor::Yellow));
        self
    }

    pub fn append(mut self, other: &Self) -> Self {
        // Nested forge diagnostics must keep their value spans after the surrounding prefix grows.
        let offset = self.plain.len();
        self.values.extend(
            other
                .values
                .iter()
                .map(|(r, color)| (r.start + offset..r.end + offset, *color)),
        );
        self.plain.push_str(&other.plain);
        self
    }

    pub fn terminal(&self) -> String {
        let mut rendered = String::new();
        let mut end = 0;
        for (range, color) in &self.values {
            rendered.push_str(&self.plain[end..range.start]);
            // Diagnostics go to stderr even when stdout is redirected to a file or pipe.
            let value = console::style(&self.plain[range.clone()]).for_stderr();
            rendered.push_str(
                &match color {
                    ValueColor::Cyan => value.cyan(),
                    ValueColor::Yellow => value.yellow(),
                }
                .to_string(),
            );
            end = range.end;
        }
        rendered.push_str(&self.plain[end..]);
        rendered
    }

    /// Preserve the source as an actual error so terminal rendering need not parse its text.
    pub fn context(self, source: anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(MessageContext {
            message: self,
            source,
        })
    }
}

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.plain.fmt(f)
    }
}

impl std::error::Error for Message {}

impl Deref for Message {
    type Target = str;

    fn deref(&self) -> &str {
        &self.plain
    }
}

impl From<String> for Message {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<&String> for Message {
    fn from(text: &String) -> Self {
        Self::new(text.clone())
    }
}

impl From<&Message> for Message {
    fn from(message: &Message) -> Self {
        message.clone()
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{message}")]
struct MessageContext {
    message: Message,
    #[source]
    source: anyhow::Error,
}

/// The causes hidden behind an error's headline, one line per entry.
///
/// A Git failure is already summarized by its short cause, so it adds nothing here.
pub fn causes(error: &anyhow::Error) -> Vec<String> {
    if error.is::<crate::git::GitCommandError>() {
        return Vec::new();
    }
    error
        .chain()
        .skip(1)
        .flat_map(|cause| {
            cause
                .to_string()
                .lines()
                .map(|line| line.trim_end().to_string())
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Foreign errors remain verbatim; only our structured diagnostics carry highlight spans.
pub fn terminal_error(error: &(dyn std::error::Error + 'static)) -> String {
    if let Some(message) = error.downcast_ref::<Message>() {
        message.terminal()
    } else if let Some(context) = error.downcast_ref::<MessageContext>() {
        context.message.terminal()
    } else {
        error.to_string()
    }
}
