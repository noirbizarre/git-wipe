//! Terminal output and prompts.
//!
//! All user-facing output goes through [`Ui`] so styling, indentation and
//! error classification stay consistent. Output methods are best-effort and
//! swallow I/O errors; prompts propagate them, since they need an answer.

use choisir::{
    Confirm, ContextPosition, Input, MultiSelect, PromptLayout, SearchMode,
    theme::{MinimalTheme, ThemeDecorator},
};
use console::{Style, Term};
use indicatif::{MultiProgress, ProgressBar, ProgressFinish, ProgressStyle};

use crate::message::Message;

/// Search branch names independently of display-only worktree paths.
fn searchable_label<'a>(value: &'a str, label: &'a str) -> (&'a str, &'a str) {
    let branch = value.strip_prefix("branch:").unwrap_or(value);
    match label.strip_prefix(branch) {
        Some(path) if path.starts_with(" (") => (branch, path),
        _ => (label, ""),
    }
}

/// Drop the keyboard footer from prompts whose keys are the usual ones. Only
/// the multi-select keeps it: nothing else would reveal how to invert it.
fn without_keybindings() -> PromptLayout {
    PromptLayout {
        keybindings_position: ContextPosition::Hidden,
        ..Default::default()
    }
}

/// Custom item hooks bypass choisir's description sanitization, so retain that boundary here.
fn prompt_text(text: &str) -> String {
    console::strip_ansi_codes(text)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Keep optional prompt cancellation compatible with the binary's error-chain check.
fn prompt_answer<T>(answer: Option<T>) -> anyhow::Result<T> {
    answer.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Interrupted, "prompt cancelled").into()
    })
}

/// A single progress block whose pending rows are replaced in place on terminals.
pub struct ProgressGroup<'a> {
    ui: &'a Ui,
    rows: Vec<String>,
    failed: bool,
    live: Option<LiveProgressGroup>,
}

struct LiveProgressGroup {
    display: MultiProgress,
    heading: ProgressBar,
    rows: Vec<ProgressBar>,
}

impl ProgressGroup<'_> {
    /// Replace one pending row without appending a second copy of its result.
    pub fn item_finished(&mut self, index: usize, text: &str, succeeded: bool) {
        let marker = if succeeded {
            console::style("✔").for_stderr().green()
        } else {
            self.failed = true;
            console::style("✘").for_stderr().red()
        };
        self.rows[index] = format!("  {marker} {text}");
        if let Some(live) = &self.live {
            live.rows[index].set_message(self.rows[index].clone());
        }
    }

    /// Leave exactly one completed block, including when output is redirected.
    pub fn finish(mut self, title: &str) {
        let marker = if self.failed {
            console::style("⚠").for_stderr().yellow()
        } else {
            console::style("✔").for_stderr().green()
        };
        let heading = format!("{marker} {}", self.ui.heading_style.apply_to(title));
        if let Some(live) = self.live.take() {
            live.heading.disable_steady_tick();
            live.heading.finish_and_clear();
            for row in &live.rows {
                row.finish_and_clear();
            }
            let _ = live.display.clear();
        }
        // MultiProgress clips tall groups to the viewport. Commit the final block
        // as ordinary output so every result reaches the terminal's scrollback.
        self.ui.write_line(&heading);
        for row in &self.rows {
            self.ui.write_line(row);
        }
    }
}

impl Drop for ProgressGroup<'_> {
    fn drop(&mut self) {
        // An unwinding operation must not leave an animation or unfinished frame behind.
        if let Some(live) = &self.live {
            live.heading.finish_and_clear();
            for row in &live.rows {
                row.finish_and_clear();
            }
            let _ = live.display.clear();
        }
    }
}

/// Return a display-friendly path with `$HOME` replaced by `~`.
///
/// Display only: the result is never fed back to git, which would not expand
/// the tilde. JSON reports keep the absolute path via
/// [`crate::report::path_string`].
pub fn tilde_path(abs: &std::path::Path) -> String {
    let abs = abs.to_string_lossy();
    if let Ok(home) = std::env::var("HOME")
        && let Some(rest) = abs.strip_prefix(&home)
    {
        return format!("~{rest}");
    }
    abs.into_owned()
}

/// Terminal handle and style presets for consistent output.
#[derive(Debug)]
pub struct Ui {
    term: Term,
    /// Where tabular *data* goes. See [`Ui::table_row`].
    stdout: Term,
    heading_style: Style,
    muted_style: Style,
    bold_style: Style,
    /// Suppress every output method (used by `--json`, where the machine
    /// readable document is the only output).
    quiet: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

impl Ui {
    /// Create a handle writing to stderr, so output never pollutes a pipe.
    pub fn new() -> Self {
        Self {
            term: Term::stderr(),
            stdout: Term::stdout(),
            // Progress titles share prompt styling on both light and dark terminals.
            // Colors follow the stream each style is written to, so that redirecting one of
            // the two never strips or leaks escape codes in the other.
            heading_style: MinimalTheme::new().prompt_style.for_stderr(),
            muted_style: Style::new().dim().for_stderr(),
            // The table header is data, written to stdout.
            bold_style: Style::new().bold(),
            quiet: false,
        }
    }

    /// Create a handle that prints nothing.
    ///
    /// Used by `--json`, where human-readable output would be noise. Prompt
    /// methods return an error instead: JSON mode implies `--yes`, so they are
    /// unreachable, and silently answering on the user's behalf would be worse
    /// than failing loudly.
    pub fn quiet() -> Self {
        Self {
            quiet: true,
            ..Self::new()
        }
    }

    /// Write a line unless muted. Every output method funnels through this.
    fn write_line(&self, line: &str) {
        if self.quiet {
            return;
        }
        let _ = self.term.write_line(line);
    }

    /// Write a line of *data* to stdout unless muted. See [`Ui::table_row`].
    fn write_data_line(&self, line: &str) {
        if self.quiet {
            return;
        }
        let _ = self.stdout.write_line(line);
    }

    fn prompt_unavailable<T>(&self) -> anyhow::Result<T> {
        anyhow::bail!("cannot prompt in --json mode")
    }

    // Output methods below are best-effort: I/O errors (e.g. broken pipe)
    // are silently discarded because failing to *display* a message should
    // not abort the cleanup workflow. Interactive methods (confirm,
    // multi_select, input) propagate errors because they need a response.

    /// Print a section heading.
    pub fn heading(&self, text: &str) {
        self.write_line(&self.heading_style.apply_to(text).to_string());
    }

    /// Animate a heading and its item rows; redirected output gets only the final block.
    /// Verbose command echoes require a plain log rather than a repainting region.
    pub fn progress_group(&self, title: &str, items: &[String], live: bool) -> ProgressGroup<'_> {
        let rows: Vec<_> = items.iter().map(|item| format!("  - {item}")).collect();
        let live = if live && !self.quiet && self.term.is_term() {
            let display = MultiProgress::new();
            let heading = display.add(
                ProgressBar::new_spinner()
                    .with_style(
                        ProgressStyle::with_template("{spinner:.blue} {msg}")
                            .expect("valid progress template"),
                    )
                    .with_message(self.heading_style.apply_to(title).to_string()),
            );
            let bars = rows
                .iter()
                .map(|row| {
                    let bar = display.add(
                        ProgressBar::new_spinner()
                            .with_style(
                                ProgressStyle::with_template("{msg}")
                                    .expect("valid progress template"),
                            )
                            .with_message(row.clone()),
                    );
                    // Static rows need an initial tick to enter MultiProgress's draw state.
                    bar.tick();
                    bar
                })
                .collect();
            heading.enable_steady_tick(std::time::Duration::from_millis(80));
            Some(LiveProgressGroup {
                display,
                heading,
                rows: bars,
            })
        } else {
            None
        };
        ProgressGroup {
            ui: self,
            rows,
            failed: false,
            live,
        }
    }

    /// Print a success message with a green checkmark prefix.
    ///
    /// The text is printed as-is (not re-colored), so callers can embed
    /// pre-styled fragments via `console::style()`.
    pub fn success(&self, text: &str) {
        self.write_line(&format!(
            "{} {text}",
            console::style("✔").for_stderr().green()
        ));
    }

    /// Print a warning with a yellow ⚠ prefix.
    ///
    /// The text is printed as-is, so callers can embed pre-styled fragments.
    pub fn warning(&self, text: &str) {
        self.write_line(&format!(
            "{} {text}",
            console::style("⚠").for_stderr().yellow()
        ));
    }

    /// Print an error with a red ✘ prefix.
    ///
    /// The text is printed as-is, so callers can embed pre-styled fragments.
    pub fn error(&self, text: &str) {
        self.write_line(&format!(
            "{} {text}",
            console::style("✘").for_stderr().red()
        ));
    }

    /// Print the report of an error that stops the run.
    pub fn fatal(&self, err: &anyhow::Error) {
        self.write_line(&crate::fatal::render(err));
    }

    /// Render a failed git operation with a friendly classification.
    ///
    /// Emits a single coloured line whose prefix is chosen from the
    /// [`GitErrorKind`] of the underlying [`GitCommandError`], so a network or
    /// auth failure reads as such instead of a bare "Failed to ...". Returns
    /// the detected kind so callers can decide whether to surface a follow-up
    /// warning (e.g. "detection may be stale").
    ///
    /// `action` is an infinitive phrase ("fetch from", "delete", "remove") and
    /// `target` the thing acted upon.
    pub fn report_failure(
        &self,
        action: &str,
        target: &str,
        err: &anyhow::Error,
    ) -> crate::git::GitErrorKind {
        use crate::git::{GitCommandError, GitErrorKind};

        let styled = console::style(target).for_stderr().red();
        if let Some(gerr) = err.downcast_ref::<GitCommandError>() {
            let cause = gerr.short_cause();
            match gerr.kind {
                GitErrorKind::Network => {
                    self.error(&format!(
                        "Network error: cannot {action} {styled} ({cause})."
                    ));
                }
                GitErrorKind::Auth => {
                    self.error(&format!(
                        "Authentication failed while trying to {action} {styled}: {cause}"
                    ));
                }
                GitErrorKind::Other => {
                    self.error(&format!("Failed to {action} {styled}: {cause}"));
                }
            }
            gerr.kind
        } else {
            self.error(&format!(
                "Failed to {action} {styled}: {}",
                crate::message::terminal_error(err.as_ref())
            ));
            GitErrorKind::Other
        }
    }

    /// Print the lines explaining the message above them, indented below it.
    pub fn details(&self, lines: &[Message]) {
        for line in lines {
            self.write_line(&format!("  {}", line.terminal()));
        }
    }

    /// Print muted/dim text.
    pub fn muted(&self, text: &str) {
        self.write_line(&self.muted_style.apply_to(text).to_string());
    }

    /// Print a blank line.
    #[cfg(test)]
    pub fn blank(&self) {
        self.write_line("");
    }

    /// Print a list of items with a bullet prefix.
    pub fn bullet_list(&self, items: &[String]) {
        for item in items {
            self.write_line(&format!("  {} {}", self.muted_style.apply_to("-"), item));
        }
    }

    /// Print an indented, dimmed line describing an action `--dry-run`
    /// suppressed.
    ///
    /// Owns both the indentation and the `(dry-run)` marker so every preview
    /// line is formatted identically.
    pub fn dry_run(&self, text: &str) {
        self.muted(&format!("  (dry-run) {text}"));
    }

    /// Print a flush-left config field with a colored label and muted defaults.
    ///
    /// Owns the label styling so callers never need
    /// to reach for the style presets themselves.
    pub fn field(&self, label: &str, value: &str) {
        self.write_line(&format!(
            "{} {}",
            self.heading_style.apply_to(format!("{label}:")),
            if value.starts_with('(') {
                self.muted_style.apply_to(value).to_string()
            } else {
                value.to_string()
            }
        ));
    }

    /// Print a table header row in bold.
    ///
    /// The caller owns the column padding: widths must be computed on the
    /// unstyled strings, since ANSI escapes would otherwise be counted as
    /// visible characters.
    pub fn table_header(&self, line: &str) {
        self.write_data_line(&self.bold_style.apply_to(line).to_string());
    }

    /// Print a pre-formatted, possibly pre-styled table row verbatim.
    ///
    /// Tables go to **stdout**, unlike every other output method: a listing is
    /// the answer the user asked for, not a log about producing it, and
    /// `git wipe status | grep` must work. During a listing nothing else writes to
    /// stdout in text mode, so the stream stays a clean, greppable table; `--json` mutes
    /// this along with everything else and prints its document instead.
    pub fn table_row(&self, line: &str) {
        self.write_data_line(line);
    }

    /// Ask for confirmation, pre-selecting `default`.
    pub fn confirm(&self, prompt: &str, default: bool) -> anyhow::Result<bool> {
        if self.quiet {
            return self.prompt_unavailable();
        }
        prompt_answer(
            Confirm::new()
                .with_prompt(prompt)
                .default(default)
                .layout(without_keybindings())
                .interact_on_opt(&self.term)?,
        )
    }

    /// Present a multi-select list. Returns the selected values.
    ///
    /// `values` are the returned items; `labels` are what the user sees;
    /// `hints` appear in cyan beside neutral dim worktree paths inline with each item
    /// (pass an empty slice to omit hints).
    /// Ctrl+A or Home inverts the whole selection, including filtered-out items.
    ///
    /// `filterable` enables case-insensitive substring typeahead over branch names
    /// (or paths for orphan worktrees)
    /// (arrow keys, Space and Enter still work while filtering; Esc clears it).
    /// PageUp/PageDown jump through these lists without changing checked items.
    /// Pass `true` for lists that can grow long (branches, worktrees);
    /// `false` keeps the plain list for short, fixed-size ones (remotes).
    pub fn multi_select(
        &self,
        prompt: &str,
        values: &[String],
        labels: &[String],
        defaults: &[bool],
        hints: &[String],
        filterable: bool,
    ) -> anyhow::Result<Vec<String>> {
        if self.quiet {
            return self.prompt_unavailable();
        }
        // Choisir rejects empty lists, but no candidates is a valid empty answer.
        if values.is_empty() {
            return Ok(Vec::new());
        }
        let selected: Vec<usize> = (0..values.len())
            .filter(|&i| defaults.get(i).copied().unwrap_or(false))
            .collect();
        let mut metadata = std::collections::HashMap::new();
        let items: Vec<_> = values
            .iter()
            .enumerate()
            .map(|(i, val)| {
                let label = labels.get(i).unwrap_or(val);
                let (name, path) = searchable_label(val, label);
                let path = prompt_text(path);
                let hint = prompt_text(hints.get(i).map(String::as_str).unwrap_or(""));
                let annotation = [
                    Style::new()
                        .for_stderr()
                        .dim()
                        .apply_to(path.trim())
                        .to_string(),
                    Style::new()
                        .for_stderr()
                        .dim()
                        .cyan()
                        .apply_to(hint.trim())
                        .to_string(),
                ]
                .into_iter()
                .filter(|part| !console::strip_ansi_codes(part).is_empty())
                .collect::<Vec<_>>()
                .join(&Style::new().for_stderr().dim().apply_to(" ").to_string());
                metadata.insert(prompt_text(name), annotation);
                (val.clone(), name)
            })
            .collect();
        let base = MinimalTheme::new();
        // Native descriptions strip ANSI and apply one style to path and status together.
        let theme = ThemeDecorator::new(&base).on_multi_select_item(
            |base, writer, text, checked, active| {
                let mut row = String::new();
                // Delegate only the name so checked coloring and search highlights cannot bleed into metadata.
                base.format_multi_select_prompt_item(&mut row, text, checked, active)?;
                if let Some(annotation) = metadata.get(console::strip_ansi_codes(text).as_ref())
                    && !annotation.is_empty()
                {
                    // Reserve choisir's outer indent and spare right-margin column, even after a resize.
                    let remaining = usize::from(self.term.size().1)
                        .saturating_sub(console::measure_text_width(&row) + 2);
                    if remaining > 3 {
                        row.push_str(&Style::new().for_stderr().dim().apply_to(" - ").to_string());
                        row.push_str(&console::truncate_str(annotation, remaining - 3, "…"));
                    }
                }
                writer.write_str(&row)
            },
        );
        let ms = MultiSelect::new()
            .with_theme(&theme)
            .with_prompt(prompt)
            .items(items)
            .min(0)
            .page_navigation(filterable)
            .search(if filterable {
                SearchMode::Typeahead
            } else {
                SearchMode::Disabled
            });
        prompt_answer(ms.defaults(&selected).interact_on_opt(&self.term)?)
    }

    /// Ask for editable text with separately styled help.
    pub fn input(&self, prompt: &str, help: &str, initial: &str) -> anyhow::Result<String> {
        if self.quiet {
            return self.prompt_unavailable();
        }
        prompt_answer(
            Input::<String>::new()
                .with_prompt(prompt)
                .with_help(help)
                // A ghost default would prevent clearing optional pattern lists.
                .with_initial_text(initial)
                .allow_empty(true)
                .layout(without_keybindings())
                .interact_on_opt(&self.term)?,
        )
    }

    /// Run `op` while showing a spinner labelled `title` on stderr.
    ///
    /// Only renders on a TTY. On non-TTY stderr (pipes, CI, tests) it runs
    /// `op` directly, without a background thread. SIGINT retains the normal
    /// process behavior rather than installing a progress-specific handler.
    ///
    /// The spinner clears its own line before returning, so callers must
    /// print any success/error line *after* this returns, never inside `op`.
    pub fn spinner<T, F>(&self, title: &str, op: F) -> T
    where
        F: FnOnce() -> T + Send,
        T: Send,
    {
        if self.quiet || !self.term.is_term() {
            return op();
        }
        let spinner = ProgressBar::new_spinner()
            .with_style(
                ProgressStyle::with_template("{spinner:.blue} {msg}")
                    .expect("valid progress template"),
            )
            .with_message(self.heading_style.apply_to(title).to_string())
            // Drop also clears the display if the operation unwinds.
            .with_finish(ProgressFinish::AndClear);
        spinner.enable_steady_tick(std::time::Duration::from_millis(80));
        let result = op();
        spinner.finish_and_clear();
        result
    }

    /// Print a summary line: "✔ 1 branch deleted." or "✔ 3 branches deleted."
    ///
    /// The count and noun are styled in cyan; the verb and period use the
    /// terminal's default colour.
    pub fn summary(&self, count: usize, singular: &str, plural: &str, verb: &str) {
        let noun = if count == 1 { singular } else { plural };
        self.success(&format!(
            "{} {verb}.",
            console::style(format!("{count} {noun}"))
                .for_stderr()
                .cyan(),
        ));
    }

    /// Print a "freed" summary line: "✔ 3.4G freed."
    ///
    /// Styled like [`Ui::summary`]: the value in cyan, the verb and period in
    /// the terminal's default colour.
    pub fn freed(&self, bytes: u64) {
        self.success(&format!(
            "{} freed.",
            console::style(crate::size::format_bytes(bytes))
                .for_stderr()
                .cyan(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{GitCommandError, GitErrorKind};

    fn git_err(kind: GitErrorKind, stderr: &str) -> anyhow::Error {
        anyhow::Error::new(GitCommandError {
            program: "git".into(),
            args: vec!["fetch".into(), "--prune".into(), "origin".into()],
            exit_code: Some(1),
            stderr: stderr.into(),
            kind,
        })
    }

    #[test]
    fn report_failure_classifies_network() {
        let ui = Ui::new();
        let err = git_err(
            GitErrorKind::Network,
            "ssh: connect to host github.com port 22: No route to host",
        );
        assert_eq!(
            ui.report_failure("fetch from", "origin", &err),
            GitErrorKind::Network
        );
    }

    #[test]
    fn report_failure_classifies_auth() {
        let ui = Ui::new();
        let err = git_err(GitErrorKind::Auth, "Permission denied (publickey).");
        assert_eq!(
            ui.report_failure("fetch from", "origin", &err),
            GitErrorKind::Auth
        );
    }

    #[test]
    fn report_failure_classifies_other() {
        let ui = Ui::new();
        let err = git_err(GitErrorKind::Other, "fatal: refusing to fetch");
        assert_eq!(
            ui.report_failure("fetch from", "origin", &err),
            GitErrorKind::Other
        );
    }

    #[test]
    fn report_failure_handles_non_git_error() {
        let ui = Ui::new();
        let err = anyhow::anyhow!("something went wrong");
        assert_eq!(
            ui.report_failure("pull", "feature", &err),
            GitErrorKind::Other
        );
    }

    #[test]
    fn the_default_ui_builds_usable_styles() {
        let ui = Ui::default();
        // Smoke test: styles should be constructable
        let styled = ui.heading_style.apply_to("test");
        assert!(styled.to_string().contains("test"));
    }

    #[test]
    fn success_does_not_panic() {
        let ui = Ui::new();
        ui.success("plain message");
        ui.success(&format!("with {} styling", console::style("cyan").cyan()));
    }

    #[test]
    fn warning_does_not_panic() {
        let ui = Ui::new();
        ui.warning("plain warning");
        ui.warning(&format!(
            "with {} styling",
            console::style("yellow").yellow()
        ));
    }

    #[test]
    fn error_does_not_panic() {
        let ui = Ui::new();
        ui.error("plain error");
        ui.error(&format!("with {} styling", console::style("red").red()));
    }

    #[test]
    fn a_singular_summary_does_not_panic() {
        let ui = Ui::new();
        ui.summary(1, "branch", "branches", "deleted");
    }

    #[test]
    fn a_plural_summary_does_not_panic() {
        let ui = Ui::new();
        ui.summary(5, "branch", "branches", "deleted");
    }

    #[test]
    fn spinner_is_noop_and_returns_value_when_not_a_tty() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let ui = Ui::new(); // stderr not a TTY under tests
        let ran = AtomicBool::new(false);
        let out: i32 = ui.spinner("work", || {
            ran.store(true, Ordering::SeqCst);
            42
        });
        assert!(ran.load(Ordering::SeqCst));
        assert_eq!(out, 42);
    }

    #[test]
    fn quiet_output_methods_do_not_panic() {
        let ui = Ui::quiet();
        ui.heading("heading");
        ui.success("success");
        ui.warning("warning");
        ui.error("error");
        ui.muted("muted");
        ui.blank();
        ui.bullet_list(&["one".to_string()]);
        ui.dry_run("would do something");
        ui.field("label", "value");
        ui.summary(2, "branch", "branches", "deleted");
        assert_eq!(
            ui.report_failure("pull", "feature", &anyhow::anyhow!("boom")),
            GitErrorKind::Other
        );
    }

    #[test]
    fn quiet_spinner_still_runs_the_operation() {
        let ui = Ui::quiet();
        assert_eq!(ui.spinner("work", || 7), 7);
    }

    #[test]
    fn quiet_prompts_fail() {
        let ui = Ui::quiet();
        assert!(ui.confirm("ok?", true).is_err());
        assert!(ui.input("name", "help", "default").is_err());
        assert!(
            ui.multi_select("pick", &["a".to_string()], &[], &[], &[], true)
                .is_err()
        );
        assert!(ui.multi_select("pick", &[], &[], &[], &[], true).is_err());
    }

    #[test]
    fn cancelling_an_optional_prompt_is_recognized_as_cancellation() {
        let error = prompt_answer::<bool>(None)
            .unwrap_err()
            .context("confirmation failed");
        assert!(crate::is_cancelled(&error));
        assert!(!prompt_answer(Some(false)).unwrap());
    }

    #[test]
    fn an_empty_candidate_list_needs_no_terminal() {
        assert!(
            Ui::new()
                .multi_select("pick", &[], &[], &[], &[], true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn branch_paths_are_metadata_instead_of_searchable_text() {
        assert_eq!(
            searchable_label("branch:topic", "topic (/tmp/topic)"),
            ("topic", " (/tmp/topic)")
        );
    }

    #[test]
    fn orphan_worktrees_remain_searchable_by_path() {
        assert_eq!(
            searchable_label("orphan-wt:/tmp/topic", "/tmp/topic"),
            ("/tmp/topic", "")
        );
    }

    #[test]
    #[cfg(unix)]
    fn tilde_path_replaces_home() {
        let home = std::env::var("HOME").expect("HOME must be set for this test");
        assert_eq!(
            tilde_path(&std::path::PathBuf::from(format!("{home}/projects/repo"))),
            "~/projects/repo"
        );
    }

    #[test]
    #[cfg(unix)]
    fn tilde_path_preserves_non_home_path() {
        assert_eq!(
            tilde_path(std::path::Path::new("/tmp/some/path")),
            "/tmp/some/path"
        );
    }

    #[test]
    #[cfg(unix)]
    fn the_home_directory_itself_is_shortened_to_a_tilde() {
        let home = std::env::var("HOME").expect("HOME must be set for this test");
        // Exact HOME path (no trailing slash) should become just "~"
        assert_eq!(tilde_path(std::path::Path::new(&home)), "~");
    }

    #[test]
    fn table_helpers_do_not_panic() {
        let ui = Ui::new();
        ui.table_header("AGE  STATUS  BRANCH  PATH");
        ui.table_row("3d   merged  feature ~/repo");
        let quiet = Ui::quiet();
        quiet.table_header("AGE");
        quiet.table_row("3d");
    }
}
