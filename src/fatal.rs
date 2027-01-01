//! Reports for the errors that stop a run.
//!
//! Modules return `anyhow::Error`; this is the only place that turns one into a
//! [`miette::Diagnostic`], for `miette-console` to lay out and color. Warnings and
//! per-item failures keep their single line, and JSON keeps the plain text.

use std::fmt;

use console::Style;
use miette::Diagnostic;
use miette_console::{ConsoleHandler, Marked, Role, Theme};

use crate::git::{GitCommandError, GitErrorKind};
use crate::message::{self, Part, ValueStyle};

/// The role of values that warnings show in yellow.
const HIGHLIGHT: Role = Role::Custom("highlight");

/// An error and its causes, with the values of our own messages still marked.
#[derive(Debug)]
struct Fatal {
    message: Text,
    help: Option<Text>,
    source: Option<Box<Fatal>>,
}

/// Text whose values are styled in a colored report, and between backticks otherwise.
#[derive(Debug)]
struct Text(Vec<Piece>);

#[derive(Debug)]
enum Piece {
    Plain(String),
    Value(Marked),
}

impl Text {
    fn plain(text: impl Into<String>) -> Self {
        Self(vec![Piece::Plain(text.into())])
    }

    fn new(parts: Vec<Part>) -> Self {
        Self(
            parts
                .into_iter()
                .map(|part| match part {
                    Part::Text(text) => Piece::Plain(text),
                    Part::Value(style, text) => Piece::Value(Marked::new(role(style), text)),
                })
                .collect(),
        )
    }
}

fn role(style: ValueStyle) -> Role {
    match style {
        ValueStyle::Cyan => Role::Identifier,
        ValueStyle::Path => Role::Path,
        ValueStyle::Yellow => HIGHLIGHT,
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|piece| match piece {
            Piece::Plain(text) => f.write_str(text),
            Piece::Value(value) => value.fmt(f),
        })
    }
}

impl Fatal {
    /// Name a network or authentication failure as such, so that users can tell at a
    /// glance "this is my network, not a bug".
    ///
    /// The classification is the [`GitErrorKind`] computed once when the command fails,
    /// which [`crate::ui::Ui::report_failure`] reads too, so every failure path agrees on
    /// *what* went wrong. The wording differs on purpose: `report_failure` words a
    /// per-item failure ("cannot delete x"), whereas this has no target, and forge errors
    /// ([`crate::forge::ForgeError`]) read as the tail of a warning sentence, hence their
    /// lower case.
    fn new(err: &anyhow::Error) -> Self {
        let causes: Vec<_> = err.chain().skip(1).collect();
        // Innermost first, because each error owns its cause.
        let source = causes.into_iter().rev().fold(None, |source, cause| {
            let message = match message::structured(cause) {
                Some(message) => Text::new(message.parts()),
                None => Text::plain(cause.to_string()),
            };
            Some(Box::new(Self {
                message,
                help: None,
                source,
            }))
        });
        let (message, help) = match err.downcast_ref::<GitCommandError>() {
            Some(git) if git.kind == GitErrorKind::Network => (
                Text::plain(format!("Network error: {}", git.short_cause())),
                None,
            ),
            Some(git) if git.kind == GitErrorKind::Auth => (
                Text::plain(format!("Authentication error: {}", git.short_cause())),
                None,
            ),
            _ => match message::structured(err.as_ref()) {
                Some(message) => {
                    let (text, help) = message.parts_and_help();
                    (Text::new(text), help.map(Text::new))
                }
                None => (Text::plain(err.to_string()), None),
            },
        };
        Self {
            message,
            help,
            source,
        }
    }
}

impl fmt::Display for Fatal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}

impl std::error::Error for Fatal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as _)
    }
}

impl Diagnostic for Fatal {
    fn help<'a>(&'a self) -> Option<Box<dyn fmt::Display + 'a>> {
        self.help.as_ref().map(|help| Box::new(help) as _)
    }
}

/// Render `err` with its causes and its advice, without a trailing newline.
///
/// Colors follow `console-colors`, like every other output.
pub fn render(err: &anyhow::Error) -> String {
    let handler = ConsoleHandler::builder()
        .theme(
            // The colors that warnings give to the same values.
            Theme::default()
                .role(Role::Identifier, Style::new().cyan())
                .role(Role::Path, Style::new().cyan())
                .role(HIGHLIGHT, Style::new().yellow()),
        )
        // A wrapped line could no longer be found by a search in a log.
        .wrap_lines(console::user_attended_stderr())
        // A path or a command cut in two could no longer be copied.
        .break_words(false)
        .build();
    handler.render(&Fatal::new(err)).trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Message;

    fn git_error(kind: GitErrorKind, stderr: &str) -> anyhow::Error {
        GitCommandError {
            program: "git".into(),
            args: vec!["fetch".into()],
            exit_code: Some(128),
            stderr: stderr.into(),
            kind,
        }
        .into()
    }

    #[test]
    fn advice_is_separate_in_a_report_and_inline_in_plain_text() {
        let err: anyhow::Error = Message::new("unknown remote ")
            .value("missing")
            .help("; ", "run `git remote`")
            .into();
        assert_eq!(err.to_string(), "unknown remote missing; run `git remote`");
        let fatal = Fatal::new(&err);
        assert_eq!(fatal.to_string(), "unknown remote `missing`");
        assert_eq!(fatal.help().unwrap().to_string(), "run `git remote`");
    }

    #[test]
    fn every_cause_is_reported_in_order_with_its_values_marked() {
        let err = Message::new("outer ")
            .value("a")
            .context(Message::new("inner ").value("b").into())
            .context("top");
        let fatal = Fatal::new(&err);
        let mut texts = vec![fatal.to_string()];
        let mut source = std::error::Error::source(&fatal);
        while let Some(cause) = source {
            texts.push(cause.to_string());
            source = cause.source();
        }
        assert_eq!(texts, ["top", "outer `a`", "inner `b`"]);
    }

    #[test]
    fn network_and_authentication_failures_are_named() {
        for (kind, expected) in [
            (GitErrorKind::Network, "Network error: first"),
            (GitErrorKind::Auth, "Authentication error: first"),
            (
                GitErrorKind::Other,
                "git fetch failed (exit status: 128):\nfirst\nsecond",
            ),
        ] {
            let fatal = Fatal::new(&git_error(kind, "first\nsecond"));
            assert_eq!(fatal.to_string(), expected);
        }
    }
}
