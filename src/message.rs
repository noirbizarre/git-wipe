//! Keep diagnostic values identifiable until terminal rendering, without coloring JSON or errors.

use std::fmt;
use std::ops::{Deref, Range};
use std::path::Path;

/// Plain text plus the value spans that the terminal should highlight.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    plain: String,
    values: Vec<(Range<usize>, ValueStyle)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueStyle {
    Cyan,
    Yellow,
    /// A path: absolute in the plain text, `~`-shortened in the terminal.
    Path,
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
            .push((start..self.plain.len(), ValueStyle::Cyan));
        self
    }

    /// Append a path. JSON consumers match it against the absolute paths they already
    /// have, so only the terminal shows the shortened form.
    pub fn path(mut self, path: &Path) -> Self {
        let start = self.plain.len();
        self = self.text(crate::report::path_string(path));
        self.values
            .push((start..self.plain.len(), ValueStyle::Path));
        self
    }

    pub fn yellow_value(mut self, value: impl fmt::Display) -> Self {
        let start = self.plain.len();
        self = self.text(value);
        self.values
            .push((start..self.plain.len(), ValueStyle::Yellow));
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
            let plain = &self.plain[range.clone()];
            let text = match color {
                ValueStyle::Path => crate::ui::tilde_path(Path::new(plain)),
                ValueStyle::Cyan | ValueStyle::Yellow => plain.to_string(),
            };
            let value = console::style(text).for_stderr();
            rendered.push_str(
                &match color {
                    ValueStyle::Cyan | ValueStyle::Path => value.cyan(),
                    ValueStyle::Yellow => value.yellow(),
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

/// The one line of an error that fits inside a warning.
///
/// A Git failure otherwise prints its whole command line and stderr.
pub fn summary(error: &anyhow::Error) -> String {
    error
        .downcast_ref::<crate::git::GitCommandError>()
        .map_or_else(|| error.to_string(), |git| git.short_cause().to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_absolute_in_plain_text_and_shortened_in_the_terminal() {
        let Some(home) = std::env::home_dir() else {
            return;
        };
        let path = home.join("projects/repo");
        let message = Message::new("Skipping ").path(&path);
        assert_eq!(
            message.to_string(),
            format!("Skipping {}", crate::report::path_string(&path))
        );
        let terminal = message.terminal();
        assert!(!terminal.contains(&*home.to_string_lossy()), "{terminal}");
        assert!(terminal.contains('~'), "{terminal}");
    }

    #[test]
    fn a_git_failure_is_summarized_on_one_line() {
        let error = anyhow::Error::new(crate::git::GitCommandError {
            program: "git".into(),
            args: vec!["status".into()],
            exit_code: Some(128),
            stderr: "fatal: first\nhint: second".into(),
            kind: crate::git::GitErrorKind::Other,
        });
        assert_eq!(summary(&error), "fatal: first");
    }
}
