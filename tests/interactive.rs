//! Real-terminal regression coverage for the prompt adapter and cleanup policy.
#![cfg(unix)]

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use portable_pty::{Child, MasterPty};
use tempfile::TempDir;

mod common;
use common::{configure, git_branches, init_repo};

struct Session {
    child: Box<dyn Child + Send + Sync>,
    // Retaining the master keeps the terminal alive and exposes input readiness.
    master: Box<dyn MasterPty + Send>,
    input: Box<dyn Write + Send>,
    output: Receiver<Vec<u8>>,
    transcript: Vec<u8>,
    consumed: usize,
    rows: u16,
    cols: u16,
}

impl Session {
    fn start(dir: &TempDir, args: &[&str]) -> Self {
        Self::start_with_rows(dir, args, 30)
    }

    fn start_with_rows(dir: &TempDir, args: &[&str], rows: u16) -> Self {
        Self::start_with_size(dir, args, rows, 140)
    }

    fn start_with_size(dir: &TempDir, args: &[&str], rows: u16, cols: u16) -> Self {
        Self::start_with_size_and_path(dir, args, rows, cols, None)
    }

    fn start_with_size_and_path(
        dir: &TempDir,
        args: &[&str],
        rows: u16,
        cols: u16,
        extra_path: Option<&std::path::Path>,
    ) -> Self {
        Self::start_configured(dir, args, rows, cols, extra_path, &[])
    }

    fn start_configured(
        dir: &TempDir,
        args: &[&str],
        rows: u16,
        cols: u16,
        extra_path: Option<&std::path::Path>,
        environment: &[(&str, &std::path::Path)],
    ) -> Self {
        let pair = portable_pty::native_pty_system()
            .openpty(portable_pty::PtySize {
                rows,
                cols,
                ..Default::default()
            })
            .unwrap();
        let mut command =
            portable_pty::CommandBuilder::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
        command.cwd(dir.path());
        command.args(args);
        for (key, value) in environment {
            command.env(key, value);
        }
        if let Some(path) = extra_path {
            let inherited = std::env::var_os("PATH").unwrap_or_default();
            let paths =
                std::iter::once(path.to_path_buf()).chain(std::env::split_paths(&inherited));
            command.env("PATH", std::env::join_paths(paths).unwrap());
        }
        command.env("TERM", "xterm-256color");
        for key in ["NO_COLOR", "FORCE_COLOR", "CLICOLOR", "CLICOLOR_FORCE"] {
            command.env_remove(key);
        }
        // Exercise styling deterministically; --no-color must still take precedence.
        command.env("FORCE_COLOR", "1");
        let child = pair.slave.spawn_command(command).unwrap();
        drop(pair.slave);
        let input = pair.master.take_writer().unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        let (sender, output) = mpsc::channel();
        // Drain independently so a repaint cannot fill the PTY and deadlock a test.
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 || sender.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            master: pair.master,
            input,
            output,
            transcript: Vec::new(),
            consumed: 0,
            rows,
            cols,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.transcript).into_owned()
    }

    fn terminal(&self) -> vt100::Parser {
        let mut terminal = vt100::Parser::new(
            self.rows.try_into().unwrap(),
            self.cols.try_into().unwrap(),
            0,
        );
        terminal.process(&self.transcript);
        terminal
    }

    fn screen(&self) -> String {
        // Indicatif pads full-width rows, which contents() joins as soft wraps.
        // Physical rows match what the user sees on screen.
        self.terminal()
            .screen()
            .rows(0, self.cols)
            .map(|row| row.trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_owned()
    }

    fn expect_screen(&mut self, description: &str, ready: impl Fn(&vt100::Screen) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if ready(self.terminal().screen()) {
                return;
            }
            // A raw substring can arrive before the rest of the frame or split across styles.
            let chunk = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| {
                    panic!("waiting for {description}: {error}\n{}", self.screen())
                });
            self.transcript.extend(chunk);
        }
    }

    fn expect(&mut self, text: &str) {
        self.expect_one_of(&[text]);
    }

    fn expect_one_of(&mut self, texts: &[&str]) -> usize {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let remaining = String::from_utf8_lossy(&self.transcript[self.consumed..]);
            for (choice, text) in texts.iter().enumerate() {
                if let Some(index) = remaining.find(text) {
                    self.consumed += index + text.len();
                    return choice;
                }
            }
            let chunk = self
                .output
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|error| panic!("waiting for {texts:?}: {error}\n{}", self.text()));
            self.transcript.extend(chunk);
        }
    }

    fn send(&mut self, keys: &[u8]) {
        use nix::sys::termios::LocalFlags;

        let deadline = Instant::now() + Duration::from_secs(15);
        // Prompts flush before entering raw mode. Sending editing/control keys
        // earlier lets the line discipline swallow Backspace or turn Ctrl+C into SIGINT.
        loop {
            let flags = self
                .master
                .get_termios()
                .expect("PTY termios must be available")
                .local_flags;
            // portable-pty may use a different nix version, but both expose the OS's flag bits.
            if flags.bits() & (LocalFlags::ICANON | LocalFlags::ECHO | LocalFlags::ISIG).bits() == 0
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "prompt did not enter raw mode\n{}",
                self.text()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        self.write_keys(keys);
    }

    fn write_keys(&mut self, keys: &[u8]) {
        self.input.write_all(keys).unwrap();
        self.input.flush().unwrap();
    }

    fn finish(&mut self, success: bool) -> portable_pty::ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                // EOF follows the final repaint; drain it before inspecting diagnostics.
                while Instant::now() < deadline {
                    match self.output.recv_timeout(Duration::from_secs(1)) {
                        Ok(chunk) => self.transcript.extend(chunk),
                        Err(_) => break,
                    }
                }
                assert_eq!(status.success(), success, "{}", self.text());
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "child did not exit\n{}",
                self.text()
            );
            if let Ok(chunk) = self.output.recv_timeout(Duration::from_millis(20)) {
                self.transcript.extend(chunk);
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // A failed expectation must neither leave a blocked child nor hang the suite.
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn git(dir: &TempDir, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir.path())
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn candidates() -> TempDir {
    let dir = init_repo();
    configure(&dir);
    git(&dir, &["branch", "alpha"]);
    git(&dir, &["branch", "beta"]);
    // The displayed alpha label contains a path, unlike its internal branch:alpha value.
    git(&dir, &["worktree", "add", "linked-alpha", "alpha"]);
    dir
}

fn clean(dir: &TempDir) -> Session {
    Session::start(
        dir,
        &[
            "--local-only",
            "--no-fetch",
            "--no-pull",
            "--no-worktrunk",
            "--no-color",
        ],
    )
}

fn assert_path_and_status_colors(session: &Session, status: &str) {
    let terminal = session.terminal();
    let (row, text) = terminal
        .screen()
        .rows(0, session.cols)
        .enumerate()
        .find(|(_, text)| text.contains(&format!("linked-alpha) {status}")))
        .expect("the path and status share the branch's row");
    let path_start = text.find(" - (").unwrap();
    let status_start = text.find(status).unwrap();
    // Terminal columns count characters, not the checkbox's UTF-8 bytes.
    let path_start = text[..path_start].chars().count();
    let status_start = text[..status_start].chars().count();
    for column in path_start..text.chars().count() {
        let cell = terminal.screen().cell(row as u16, column as u16).unwrap();
        assert!(cell.dim(), "{text}: column {column} is not dim");
        let expected = if column < status_start {
            vt100::Color::Default
        } else {
            vt100::Color::Idx(6)
        };
        assert_eq!(cell.fgcolor(), expected, "{text}: column {column}");
    }
}

#[test]
fn a_gone_upstream_tip_changed_during_selection_keeps_its_worktree() {
    let dir = candidates();
    std::fs::write(dir.path().join("linked-alpha/new.txt"), "unmerged work").unwrap();
    git(&dir, &["-C", "linked-alpha", "add", "new.txt"]);
    git(
        &dir,
        &["-C", "linked-alpha", "commit", "-m", "unmerged work"],
    );
    git(&dir, &["config", "branch.alpha.remote", "."]);
    git(
        &dir,
        &["config", "branch.alpha.merge", "refs/heads/deleted"],
    );
    let mut session = clean(&dir);
    session.expect("upstream gone + worktree");
    git(
        &dir,
        &[
            "-C",
            "linked-alpha",
            "commit",
            "--allow-empty",
            "-m",
            "concurrent work",
        ],
    );
    let expected = git(&dir, &["rev-parse", "alpha"]);
    session.send(b"\r");
    session.finish(true);
    assert_eq!(git(&dir, &["rev-parse", "alpha"]), expected);
    assert!(dir.path().join("linked-alpha/new.txt").exists());
    assert!(session.text().contains("tip changed since analysis"));
}

#[test]
fn a_tip_changed_during_selection_keeps_its_branch_and_worktree() {
    let dir = candidates();
    let mut session = clean(&dir);
    session.expect("branch + worktree");
    git(
        &dir,
        &[
            "-C",
            "linked-alpha",
            "commit",
            "--allow-empty",
            "-m",
            "concurrent work",
        ],
    );
    let expected = git(&dir, &["rev-parse", "alpha"]);
    session.send(b"\r");
    session.finish(true);
    assert_eq!(git(&dir, &["rev-parse", "alpha"]), expected);
    assert!(dir.path().join("linked-alpha").exists());
    assert!(session.text().contains("tip changed since analysis"));
}

#[test]
fn accepting_defaults_deletes_values_rather_than_display_labels() {
    let dir = candidates();
    let mut session = clean(&dir);
    session.expect("branch + worktree");
    session.send(b"\r");
    session.finish(true);
    assert_eq!(git_branches(&dir), ["main"]);
    assert!(!dir.path().join("linked-alpha").exists());
    assert!(!session.text().contains("\x1b[36m"));
    let screen = session.screen();
    assert!(!screen.contains("Found "), "{screen}");
    let summary = screen
        .lines()
        .find(|line| line.starts_with("Select branches to delete ·"))
        .expect("the accepted prompt remains visible");
    assert!(summary.contains("alpha, beta"), "{summary}");
    assert!(!summary.contains("linked-alpha"), "{summary}");
    assert!(!summary.contains("branch + worktree"), "{summary}");
}

#[test]
fn forced_removal_keeps_metadata_in_options_but_only_names_in_the_accepted_summary() {
    let dir = candidates();
    std::fs::write(dir.path().join("linked-alpha/untracked.txt"), "keep me").unwrap();
    let mut session = clean(&dir);
    session.expect("branch + worktree");
    // Dirty worktrees are opt-in even in the initial branch selection.
    session.send(b" \r");
    session.expect("Select worktrees to force-remove");
    session.expect("Esc");
    let screen = session.screen();
    assert!(screen.contains("linked-alpha) dirty"), "{screen}");
    assert!(!screen.contains("need forced removal"), "{screen}");
    assert!(!screen.contains("unselected will be skipped"), "{screen}");
    session.send(b" \r");
    session.finish(true);
    let screen = session.screen();
    let summary = screen
        .lines()
        .find(|line| line.starts_with("Select worktrees to force-remove ·"))
        .expect("the accepted force-removal prompt remains visible");
    assert!(summary.ends_with("alpha"), "{summary}");
    assert!(!summary.contains("linked-alpha"), "{summary}");
    assert!(!summary.contains("dirty"), "{summary}");
    assert!(!dir.path().join("linked-alpha").exists());
    assert_eq!(git_branches(&dir), ["main"]);
}

#[test]
fn forced_removal_status_is_cyan_while_the_path_stays_neutral() {
    let dir = candidates();
    std::fs::write(dir.path().join("linked-alpha/untracked.txt"), "keep me").unwrap();
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
    );
    session.expect("Esc");
    session.send(b" \r");
    session.expect("Select worktrees to force-remove");
    session.expect("Esc");
    assert_path_and_status_colors(&session, "dirty");
    session.send(b" ");
    session.expect("Esc");
    assert_path_and_status_colors(&session, "dirty");
    session.send(b"alpha");
    session.expect("\x1b[33malpha");
    session.expect("Esc");
    assert_path_and_status_colors(&session, "dirty");
    session.send(b"\x03");
    session.finish(false);
    assert!(dir.path().join("linked-alpha/untracked.txt").exists());
}

#[test]
fn removal_spinners_color_branch_and_orphan_worktree_paths() {
    for orphan in [false, true] {
        for no_color in [false, true] {
            let dir = candidates();
            let path = dir.path().join("linked-alpha").canonicalize().unwrap();
            if orphan {
                git(&dir, &["update-ref", "-d", "refs/heads/alpha"]);
            }
            let bin = tempfile::tempdir().unwrap();
            let wt = bin.path().join("wt");
            // Wait for terminal input so the spinner remains observable without timing sleeps.
            std::fs::write(&wt, "#!/bin/sh\nif [ \"$1\" = --version ]; then exit 0; fi\nif [ \"$2\" = --help ]; then echo --no-delete-branch; exit 0; fi\nread -r answer </dev/tty\nexec git worktree remove --force ./linked-alpha\n").unwrap();
            std::fs::set_permissions(&wt, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
            let mut args = vec![
                "--yes",
                "--local-only",
                "--no-fetch",
                "--no-pull",
                "--worktrunk",
            ];
            if no_color {
                args.push("--no-color");
            }
            let mut session =
                Session::start_with_size_and_path(&dir, &args, 30, 140, Some(bin.path()));
            let title = format!("Removing worktree {}…", path.display());
            session.expect_screen(&title, |screen| screen.contents().contains(&title));
            assert_eq!(
                session
                    .text()
                    .contains(&format!("\x1b[36m{}\x1b[0m", path.display())),
                !no_color,
                "{:?}",
                session.text()
            );
            session.write_keys(b"\n");
            session.finish(true);
            assert!(!path.exists());
        }
    }
}

#[test]
fn worktrunk_dry_run_reports_shared_branch_deletion_without_its_worktree_path() {
    let dir = init_repo();
    configure(&dir);
    git(&dir, &["checkout", "-b", "feature/squashed"]);
    std::fs::write(dir.path().join("feature.txt"), "feature work").unwrap();
    git(&dir, &["add", "feature.txt"]);
    git(&dir, &["commit", "-m", "feature work"]);
    git(&dir, &["checkout", "main"]);
    git(&dir, &["merge", "--squash", "feature/squashed"]);
    git(&dir, &["commit", "-m", "squash feature"]);
    git(
        &dir,
        &["worktree", "add", "linked-squashed", "feature/squashed"],
    );
    // Discovery still invokes wt --version during dry-run; avoid a host dependency.
    let bin = tempfile::tempdir().unwrap();
    let wt = bin.path().join("wt");
    std::fs::write(&wt, "#!/bin/sh\n[ \"$1\" = --version ]\n").unwrap();
    std::fs::set_permissions(&wt, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    for no_color in [false, true] {
        let mut args = vec![
            "--yes",
            "--local-only",
            "--no-fetch",
            "--no-pull",
            "--worktrunk",
            "--dry-run",
        ];
        if no_color {
            args.push("--no-color");
        }
        let mut session = Session::start_with_size_and_path(&dir, &args, 30, 140, Some(bin.path()));
        session.finish(true);
        let screen = session.screen();
        let notice = screen
            .lines()
            .find(|line| line.contains("Would delete local branch"))
            .expect("shared branch deletion is previewed");
        assert_eq!(
            notice.trim(),
            "(dry-run) Would delete local branch feature/squashed."
        );
        assert_eq!(
            session.text().contains("\x1b[36mfeature/squashed\x1b[0m"),
            !no_color,
            "{:?}",
            session.text()
        );
    }
}

#[test]
fn empty_remote_results_style_the_remote_name_without_quotes() {
    let dir = init_repo();
    configure(&dir);
    git(
        &dir,
        &["remote", "add", "origin", dir.path().to_str().unwrap()],
    );
    git(&dir, &["fetch", "origin"]);
    for no_color in [false, true] {
        let mut args = vec!["--yes", "--remote-only", "--no-fetch", "--no-pull"];
        if no_color {
            args.push("--no-color");
        }
        let mut session = Session::start(&dir, &args);
        session.finish(true);
        let transcript = session.text();
        assert!(
            session
                .screen()
                .contains("No merged remote branches on origin."),
            "{transcript:?}"
        );
        assert_eq!(
            transcript.contains("\x1b[36morigin\x1b[0m"),
            !no_color,
            "{transcript:?}"
        );
    }
}

#[test]
fn paging_filtered_branches_preserves_hidden_checks_and_result_order() {
    fn focused_branch(screen: &vt100::Screen) -> Option<String> {
        screen
            .rows(0, 140)
            .find(|row| row.trim_start().starts_with('>'))
            .and_then(|row| row.split_whitespace().nth(2).map(str::to_owned))
    }

    let dir = init_repo();
    configure(&dir);
    let branches: Vec<_> = (0..20).map(|i| format!("branch-{i:02}")).collect();
    for branch in &branches {
        git(&dir, &["branch", branch]);
    }
    let mut session = Session::start_with_rows(
        &dir,
        &[
            "--local-only",
            "--no-fetch",
            "--no-pull",
            "--no-worktrunk",
            "--no-color",
        ],
        10,
    );
    session.expect("Esc");
    session.send(b"\x01 ");
    session.expect("Esc");
    session.send(b"\x1b[6~");
    session.expect_screen("a page jump beyond the next branch", |screen| {
        focused_branch(screen).is_some_and(|name| name.as_str() > "branch-01")
    });
    let paged = focused_branch(session.terminal().screen()).unwrap();
    assert_ne!(paged, "branch-19");
    session.send(b" ");
    session.send(b"branch-19");
    session.expect_screen("the filtered last branch", |screen| {
        focused_branch(screen).as_deref() == Some("branch-19")
    });
    session.send(b" \x1b");
    session.expect_screen("the unfiltered list", |screen| {
        screen.rows(0, 140).any(|row| row.contains("branch-18"))
    });
    session.send(b"\x1b[5~");
    session.expect_screen("a page jump back", |screen| {
        focused_branch(screen).is_some_and(|name| name.as_str() < "branch-18")
    });
    session.send(b"\r");
    session.finish(true);
    let deleted = ["branch-00", paged.as_str(), "branch-19"];
    let remaining: Vec<_> = branches
        .iter()
        .map(String::as_str)
        .filter(|name| !deleted.contains(name))
        .chain(["main"])
        .collect();
    assert_eq!(git_branches(&dir), remaining);
    assert!(
        session.text().contains(&deleted.join(", ")),
        "{}",
        session.text()
    );
}

#[test]
fn fetch_and_pull_headings_remain_bold_and_neutral() {
    use std::os::unix::fs::PermissionsExt;

    struct UploadPackGate(TempDir);
    impl Drop for UploadPackGate {
        fn drop(&mut self) {
            // Release either phase on assertion failure so a Git grandchild cannot hang.
            for phase in ["fetch", "pull"] {
                let _ = std::fs::write(self.0.path().join(phase), "");
            }
        }
    }

    fn assert_heading(session: &Session, heading: &str) {
        let terminal = session.terminal();
        let (row, text) = terminal
            .screen()
            .rows(0, session.cols)
            .enumerate()
            .find(|(_, text)| text.contains(heading))
            .unwrap_or_else(|| panic!("missing {heading}: {}", session.screen()));
        let start = text[..text.find(heading).unwrap()].chars().count();
        // Only title cells are neutral; activity and outcome markers retain semantic colors.
        for col in start..start + heading.chars().count() {
            let cell = terminal.screen().cell(row as u16, col as u16).unwrap();
            assert!(cell.bold(), "{heading}: column {col}");
            assert_eq!(cell.fgcolor(), vt100::Color::Default, "{heading}");
        }
    }

    let dir = candidates();
    git(
        &dir,
        &["remote", "add", "origin", dir.path().to_str().unwrap()],
    );
    git(&dir, &["fetch", "origin"]);
    git(&dir, &["branch", "--set-upstream-to=origin/main", "main"]);
    let gate = UploadPackGate(tempfile::tempdir().unwrap());
    let script = gate.0.path().join("upload-pack");
    std::fs::write(
        &script,
        r#"#!/bin/sh
set -eu
gate=$(dirname "$0")
phase=fetch
if [ -f "$gate/entered" ]; then phase=pull; fi
touch "$gate/entered"
attempts=0
while [ ! -f "$gate/$phase" ]; do
    attempts=$((attempts + 1))
    if [ "$attempts" -gt 1500 ]; then exit 1; fi
    sleep 0.01
done
exec git-upload-pack "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(
        &dir,
        &[
            "config",
            "remote.origin.uploadpack",
            script.to_str().unwrap(),
        ],
    );
    let mut session = Session::start(&dir, &["--local-only", "--no-worktrunk"]);
    for (phase, heading) in [
        ("fetch", "Fetching and pruning 1 remote(s):"),
        ("pull", "Pulling 1 target branch(es):"),
    ] {
        session.expect_screen(heading, |screen| screen.contents().contains(heading));
        assert_heading(&session, heading);
        std::fs::write(gate.0.path().join(phase), "").unwrap();
    }
    session.expect("Select branches to delete");
    session.expect("Esc");
    assert_heading(&session, "Fetched and pruned 1 remote(s):");
    assert_heading(&session, "Pulled 1 target branch(es):");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn completed_fetch_and_pull_replace_their_pending_blocks_without_blank_lines() {
    let dir = candidates();
    git(
        &dir,
        &["remote", "add", "origin", dir.path().to_str().unwrap()],
    );
    git(&dir, &["fetch", "origin"]);
    git(&dir, &["branch", "--set-upstream-to=origin/main", "main"]);
    let mut session = Session::start(&dir, &["--local-only", "--no-worktrunk", "--no-color"]);
    session.expect("Select branches to delete");
    session.expect("Esc");
    let screen = session.screen();
    assert!(
        screen.starts_with(concat!(
            "✔ Fetched and pruned 1 remote(s):\n",
            "  ✔ origin updated\n",
            "✔ Pulled 1 target branch(es):\n",
            "  ✔ main updated\n",
            "Select branches to delete ›",
        )),
        "{screen}"
    );
    assert_eq!(screen.matches("origin updated").count(), 1, "{screen}");
    assert_eq!(screen.matches("main updated").count(), 1, "{screen}");
    assert!(!screen.contains("Remotes updated"), "{screen}");
    assert!(!screen.contains("Fetching"), "{screen}");
    assert!(!screen.contains("Pulling"), "{screen}");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn a_failed_remote_stays_visible_alongside_successful_results_and_diagnostics() {
    let dir = candidates();
    git(
        &dir,
        &["remote", "add", "origin", dir.path().to_str().unwrap()],
    );
    git(
        &dir,
        &[
            "remote",
            "add",
            "broken",
            dir.path().join("missing.git").to_str().unwrap(),
        ],
    );
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-pull", "--no-worktrunk", "--no-color"],
    );
    session.expect("Select branches to delete");
    session.expect("Esc");
    let screen = session.screen();
    assert!(
        screen.starts_with(concat!(
            "⚠ Fetch and prune finished for 2 remote(s), 1 failed:\n",
            "  ✘ broken failed\n",
            "  ✔ origin updated\n",
        )),
        "{screen}"
    );
    assert!(screen.contains("Failed to fetch from"), "{screen}");
    assert!(
        screen.contains("Continuing without 1 remote(s)"),
        "{screen}"
    );
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn branch_paths_are_dimmed_and_status_is_cyan_on_the_same_row() {
    fn assert_metadata_and_heading(session: &Session) {
        assert_path_and_status_colors(session, "branch + worktree");
        let mut terminal = vt100::Parser::new(30.try_into().unwrap(), 140.try_into().unwrap(), 0);
        terminal.process(&session.transcript);
        let heading_row = terminal
            .screen()
            .rows(0, 140)
            .position(|row| row.starts_with("Select branches to delete ›"))
            .expect("the selection prompt is visible");
        let heading = terminal.screen().cell(heading_row as u16, 0).unwrap();
        assert!(heading.bold());
        assert_eq!(heading.fgcolor(), vt100::Color::Default);
    }

    let dir = candidates();
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
    );
    session.expect("branch + worktree");
    let transcript = session.text();
    let plain = session.screen();
    assert!(
        plain
            .lines()
            .any(|line| line.starts_with("Select branches to delete ›")),
        "{transcript:?}"
    );
    assert!(
        plain
            .lines()
            .any(|line| line.contains("alpha - (")
                && line.contains("linked-alpha) branch + worktree")),
        "{transcript:?}"
    );
    assert_metadata_and_heading(&session);
    assert!(transcript.contains("\x1b[33m>\x1b[0m"), "{transcript:?}");
    assert!(transcript.contains("\x1b[32m✔\x1b[0m"), "{transcript:?}");
    assert!(
        transcript.contains("\x1b[32malpha\x1b[0m"),
        "{transcript:?}"
    );
    session.expect("Esc");
    session.send(b" ");
    session.expect("⬚ alpha");
    session.expect("Esc");
    assert_metadata_and_heading(&session);
    // Search highlights still belong to the branch, with metadata styled separately.
    session.send(b"alpha");
    session.expect("\x1b[33malpha");
    session.expect("Esc");
    assert_metadata_and_heading(&session);
    session.send(b"\x03");
    session.finish(false);
    assert_eq!(git_branches(&dir), ["alpha", "beta", "main"]);
}

#[test]
fn narrow_branch_options_clip_metadata_without_wrapping_or_losing_the_name() {
    let dir = candidates();
    let mut session = Session::start_with_size(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
        30,
        40,
    );
    session.expect("Esc");
    let screen = session.screen();
    let row = screen
        .lines()
        .find(|line| line.contains("alpha - ("))
        .unwrap();
    assert!(row.ends_with('…'), "{screen}");
    assert!(row.chars().count() < 40, "{screen}");
    assert!(!screen.contains("linked-alpha"), "{screen}");
    assert!(screen.lines().any(|line| line.contains("beta")), "{screen}");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn typing_a_branch_query_removes_nonmatching_rows_from_the_frame() {
    let dir = candidates();
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
    );
    session.expect("Esc");
    session.send(b"alpha");
    session.expect("\x1b[33malpha\x1b[0m");
    session.expect("Esc");
    let transcript = session.text();
    let plain = console::strip_ansi_codes(&transcript);
    let frame = plain.rsplit("Select branches to delete").next().unwrap();
    assert!(frame.contains("alpha"), "{frame}");
    assert!(!frame.contains("beta"), "{frame}");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn typeahead_searches_branch_names_without_matching_display_paths() {
    let dir = init_repo();
    configure(&dir);
    for (branch, path) in [
        ("feat/yesno-filter", "git-tpl/feat-yesno-filter"),
        ("refactor/dialoger", "git-tpl/refactor-dialoger"),
    ] {
        git(&dir, &["branch", branch]);
        git(&dir, &["worktree", "add", path, branch]);
    }
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
    );
    session.expect("Esc");
    session.send(b"filter");
    // Every intermediate repaint has the same footer; the full highlighted query
    // synchronizes with the final frame rather than an earlier partial search.
    session.expect("\x1b[33mfilter\x1b[0m");
    session.expect("Esc");
    let transcript = session.text();
    let plain = console::strip_ansi_codes(&transcript);
    let frame = plain.rsplit("Select branches to delete").next().unwrap();
    assert!(frame.contains("feat/yesno-filter"), "{frame}");
    assert!(!frame.contains("refactor/dialoger"), "{frame}");
    assert!(!frame.contains("refactor-dialoger"), "{frame}");
    session.send(b"\x1b");
    session.expect("refactor/dialoger");
    session.expect("Esc");
    session.send(b"git-tpl");
    session.expect("No matching options");
    session.expect("Esc");
    let screen = session.screen();
    assert!(!screen.contains("feat/yesno-filter"), "{screen}");
    assert!(!screen.contains("refactor/dialoger"), "{screen}");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn typeahead_matches_case_insensitive_substrings_but_not_scattered_letters() {
    let dir = init_repo();
    configure(&dir);
    git(&dir, &["branch", "feature/FILTER"]);
    git(&dir, &["branch", "f-i-l-t-e-r"]);
    let mut session = Session::start(
        &dir,
        &["--local-only", "--no-fetch", "--no-pull", "--no-worktrunk"],
    );
    session.expect("Esc");
    session.send(b"filter");
    session.expect("\x1b[33mFILTER\x1b[0m");
    session.expect("Esc");
    let transcript = session.text();
    let plain = console::strip_ansi_codes(&transcript);
    let frame = plain.rsplit("Select branches to delete").next().unwrap();
    assert!(frame.contains("feature/FILTER"), "{frame}");
    assert!(!frame.contains("f-i-l-t-e-r"), "{frame}");
    session.send(b"\x03");
    session.finish(false);
}

#[test]
fn filtered_inversion_keeps_hidden_items_and_allows_no_selection() {
    for (keys, expected) in [
        // Deselect everything, search alpha, then invert globally and uncheck alpha.
        (b"\x01alpha\x01 \r".as_slice(), vec!["alpha", "main"]),
        // Filtering alone must not discard the preselected hidden beta branch.
        (b"alpha\r".as_slice(), vec!["main"]),
        (b"\x01\r".as_slice(), vec!["alpha", "beta", "main"]),
    ] {
        let dir = candidates();
        let mut session = clean(&dir);
        session.expect("branch + worktree");
        session.send(keys);
        session.finish(true);
        assert_eq!(git_branches(&dir), expected, "{}", session.text());
    }
}

#[test]
fn clearing_search_then_cancelling_does_not_delete_anything() {
    for cancel in [b"\x1b".as_slice(), b"\x03".as_slice()] {
        let dir = candidates();
        let mut session = clean(&dir);
        session.expect("branch + worktree");
        session.send(b"not-a-branch");
        session.expect("No matching options");
        session.send(b"\x1b");
        session.expect("branch + worktree");
        session.send(cancel);
        session.finish(false);
        assert!(session.text().contains("Cancelled."), "{}", session.text());
        assert_eq!(git_branches(&dir), ["alpha", "beta", "main"]);
        assert!(dir.path().join("linked-alpha").exists());
    }
}

#[test]
fn invalid_setup_globs_leave_first_run_and_existing_configuration_untouched() {
    for configured in [false, true] {
        for key in ["protected", "ignore"] {
            let dir = init_repo();
            if configured {
                configure(&dir);
            }
            let path = dir.path().join(".git/config");
            let before = std::fs::read(&path).unwrap();
            let mut session = Session::start(&dir, &["setup", "--no-color"]);
            session.expect("Which branches should be protected from deletion?");
            session.send(b"\r");
            session.expect("Additional patterns to protect");
            session.send(if key == "protected" { b"[\r" } else { b"\r" });
            session.expect("Branch patterns to ignore entirely");
            session.send(if key == "ignore" { b"[\r" } else { b"\r" });
            if session.expect_one_of(&["Worktrunk detected:", "invalid wipe."]) == 0 {
                session.send(b"\r");
            }
            session.finish(false);
            assert!(
                session.text().contains(&format!("wipe.{key}")),
                "{}",
                session.text()
            );
            assert!(session.text().contains("invalid branch glob"));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }
}

#[test]
fn setup_keeps_inherited_defaults_live_and_unprompted_values_verbatim() {
    for global in [false, true] {
        let dir = init_repo();
        let source = dir.path().join("inherited.config");
        let included = dir.path().join("included.config");
        std::fs::write(&included, "[wipe]\nprotected = main\nignore = wip/*\njobs = 04\nignorelocks = off\nforge = true\n").unwrap();
        std::fs::write(
            &source,
            format!(
                "[include]\npath = {}\n[wipe]\nnoremote = true\nremote = origin\n",
                included.display()
            ),
        )
        .unwrap();
        if !global {
            git(&dir, &["config", "include.path", source.to_str().unwrap()]);
        }
        git(
            &dir,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/example.git",
            ],
        );
        let before = std::fs::read(dir.path().join(".git/config")).unwrap();
        let environment = if global {
            vec![("GIT_CONFIG_GLOBAL", source.as_path())]
        } else {
            vec![]
        };
        let mut session =
            Session::start_configured(&dir, &["setup", "--no-color"], 30, 140, None, &environment);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        session.send(b"\r");
        session.expect("Branch patterns to ignore entirely");
        session.send(b"\r");
        session.expect("Which remotes should merged branches be deleted from?");
        session.send(b"\r");
        if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
            session.send(b"\r");
            session.expect("GitHub detected:");
        }
        session.send(b"\r");
        session.finish(true);
        assert_eq!(
            std::fs::read(dir.path().join(".git/config")).unwrap(),
            before
        );
        // A later source edit must stay effective, rather than being shadowed by setup.
        std::fs::write(&included, "[wipe]\nprotected = release/*\njobs = 7\n").unwrap();
        let mut command = std::process::Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
        command
            .current_dir(dir.path())
            .args(["config", "list", "--json"]);
        for (key, value) in &environment {
            command.env(key, value);
        }
        let output = command.output().unwrap();
        assert!(output.status.success());
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["protected"], serde_json::json!(["release/*"]));
        assert_eq!(report["jobs"], 7);
    }
}

#[test]
fn setup_rejects_inherited_list_removals_before_saving_any_answers() {
    for key in ["protected", "ignore", "remote"] {
        let dir = init_repo();
        let source = dir.path().join("inherited.config");
        let value = if key == "remote" {
            "origin"
        } else {
            "inherited"
        };
        let content = format!("[wipe]\nprotected = main\n{key} = {value}\n");
        std::fs::write(&source, &content).unwrap();
        git(&dir, &["config", "include.path", source.to_str().unwrap()]);
        git(&dir, &["remote", "add", "origin", "/unused/remote.git"]);
        if key == "remote" {
            git(&dir, &["remote", "add", "upstream", "/unused/upstream.git"]);
        }
        let path = dir.path().join(".git/config");
        let before = std::fs::read(&path).unwrap();
        let mut session = Session::start(&dir, &["setup", "--no-color"]);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        if key == "protected" {
            session.expect("› inherited");
            session.send(b"\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7frelease/*\r");
        } else {
            session.send(b"release/*\r");
        }
        session.expect("Branch patterns to ignore entirely");
        if key == "ignore" {
            session.expect("› inherited");
            session.send(b"\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7f\x7f\r");
        } else {
            session.send(b"\r");
        }
        session.expect("Which remotes should merged branches be deleted from?");
        if key == "remote" {
            // Replacing inherited destinations is still rejected; disabling is a scalar edit.
            session.send(b" \x1b[B ");
        }
        session.send(b"\r");
        if session.expect_one_of(&["Worktrunk detected:", "cannot remove inherited"]) == 0 {
            session.send(b"\r");
        }
        session.finish(false);
        let plain = console::strip_ansi_codes(&session.text()).into_owned();
        assert!(plain.contains(&format!("inherited wipe.{key}")), "{plain}");
        assert!(plain.contains(source.to_str().unwrap()), "{plain}");
        assert!(plain.contains("--show-origin"), "{plain}");
        assert_eq!(std::fs::read(path).unwrap(), before);
        assert_eq!(std::fs::read_to_string(source).unwrap(), content);
    }
}

#[test]
fn invalid_existing_configuration_aborts_setup_without_resetting_it() {
    let dir = init_repo();
    configure(&dir);
    git(&dir, &["config", "wipe.jobs", "invalid"]);
    let path = dir.path().join(".git/config");
    let before = std::fs::read(&path).unwrap();
    let mut session = Session::start(&dir, &["setup", "--no-color"]);
    session.finish(false);
    assert!(session.text().contains("wipe.jobs"), "{}", session.text());
    assert!(session.text().contains("git wipe config set"));
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[test]
fn setup_can_disable_and_reenable_inherited_remote_deletion_without_writing_its_source() {
    for global in [false, true] {
        let dir = init_repo();
        let source = dir.path().join("inherited.config");
        let content = "[wipe]\nprotected = main\nremote = origin\n";
        std::fs::write(&source, content).unwrap();
        if !global {
            git(&dir, &["config", "include.path", source.to_str().unwrap()]);
        }
        git(&dir, &["remote", "add", "origin", "/unused/remote.git"]);
        let environment = if global {
            vec![("GIT_CONFIG_GLOBAL", source.as_path())]
        } else {
            vec![]
        };
        for (toggle, disabled) in [(true, true), (false, true), (true, false)] {
            let mut session = Session::start_configured(
                &dir,
                &["setup", "--no-color"],
                30,
                140,
                None,
                &environment,
            );
            session.expect("Which branches should be protected from deletion?");
            session.send(b"\r");
            session.expect("Additional patterns to protect");
            session.send(b"\r");
            session.expect("Branch patterns to ignore entirely");
            session.send(b"\r");
            session.expect("Which remotes should merged branches be deleted from?");
            if toggle {
                session.send(b" ");
            }
            session.send(b"\r");
            if session.expect_one_of(&["Worktrunk detected:", "Configuration saved"]) == 0 {
                session.send(b"\r");
            }
            session.finish(true);
            assert_eq!(std::fs::read_to_string(&source).unwrap(), content);
            let local = git(&dir, &["config", "--local", "--no-includes", "--list"]);
            assert!(
                local.contains(&format!("wipe.noremote={disabled}")),
                "{local}"
            );
            assert!(!local.contains("wipe.remote="), "{local}");
            let mut command = std::process::Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
            command
                .current_dir(dir.path())
                .args(["config", "list", "--json"]);
            for (key, value) in &environment {
                command.env(key, value);
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{output:?}");
            let config: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(config["no_remote"], disabled);
            assert_eq!(config["remotes"], serde_json::json!(["origin"]));
        }
    }
}

#[test]
fn setup_with_no_selected_remotes_persists_disabled_deletion_and_can_enable_it_again() {
    let dir = init_repo();
    configure(&dir);
    git(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/example.git",
        ],
    );
    for enable in [false, false, true] {
        let mut session = Session::start(&dir, &["setup", "--no-color"]);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        session.send(b"\r");
        session.expect("Branch patterns to ignore entirely");
        session.send(b"\r");
        session.expect("on the remote repositories");
        session.expect("Which remotes should merged branches be deleted from?");
        let was_disabled =
            git(&dir, &["config", "--get-regexp", "^wipe\\."]).contains("wipe.noremote true");
        if enable == was_disabled {
            // Space toggles the only remote; Enter accepts an empty selection too.
            session.send(b" ");
        }
        session.send(b"\r");
        if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
            session.send(b"\r");
            session.expect("GitHub detected:");
        }
        session.send(b"\r");
        session.finish(true);
        assert_eq!(
            git(&dir, &["config", "--get", "wipe.noremote"]),
            if enable { "false\n" } else { "true\n" }
        );
        if enable {
            assert_eq!(
                git(&dir, &["config", "--get-all", "wipe.remote"]),
                "origin\n"
            );
        }
    }
}

#[test]
fn setup_without_available_remotes_keeps_deletion_disabled_when_a_remote_is_added_later() {
    let dir = init_repo();
    let mut session = Session::start(&dir, &["setup", "--no-color"]);
    session.expect("Which branches should be protected from deletion?");
    session.send(b"\r");
    session.expect("Additional patterns to protect");
    session.send(b"\r");
    session.expect("Branch patterns to ignore entirely");
    session.send(b"\r");
    if session.expect_one_of(&["Worktrunk detected:", "Configuration saved"]) == 0 {
        session.send(b"\r");
    }
    session.finish(true);
    assert_eq!(git(&dir, &["config", "--get", "wipe.noremote"]), "true\n");
    git(&dir, &["remote", "add", "origin", "/unused/remote.git"]);
    let mut session = Session::start(
        &dir,
        &[
            "--dry-run",
            "--yes",
            "--no-fetch",
            "--no-pull",
            "--no-worktrunk",
            "--no-color",
        ],
    );
    session.finish(true);
    assert!(!session.text().contains("Scanning origin"));
    assert!(!session.text().contains("merged remote branch"));
}

#[test]
fn setup_preserves_editable_defaults_and_accepts_empty_patterns() {
    for forge_default in ["false", "true"] {
        let dir = init_repo();
        configure(&dir);
        git(&dir, &["config", "wipe.forge", forge_default]);
        git(&dir, &["config", "wipe.ignorelocks", "false"]);
        git(&dir, &["config", "--add", "wipe.protected", "release/*"]);
        git(&dir, &["config", "wipe.ignore", "wip/*"]);
        git(
            &dir,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/example.git",
            ],
        );
        let mut session = Session::start(&dir, &["setup", "--no-color"]);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        // Accept the editable initial value unchanged.
        session.send(b"\r");
        // Wait for the editable initial value, not just the prompt that precedes it.
        session.expect("Comma-separated, e.g. wip/*");
        session.expect("› wip/*");
        session.send(b"\x7f\x7f\x7f\x7f\x7f\r");
        session.expect("Which remotes should merged branches be deleted from?");
        session.send(b"\r");
        // Worktrunk availability is machine-dependent; answer its default if offered.
        if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
            session.send(b"\r");
            session.expect("GitHub detected:");
        }
        session.send(b"\r");
        session.finish(true);
        let transcript = session.text();
        let plain = console::strip_ansi_codes(&transcript);
        assert!(!plain.lines().any(|line| line.starts_with("? ")), "{plain}");
        assert_eq!(
            git(&dir, &["config", "--get-all", "wipe.protected"]),
            "main\nrelease/*\n"
        );
        let config = git(&dir, &["config", "--get-regexp", "^wipe\\."]);
        assert!(config.contains("wipe.ignorelocks false"), "{config}");
        assert!(!config.contains("wipe.ignore "), "{config}");
        assert!(
            config.contains(&format!("wipe.forge {forge_default}")),
            "{config}"
        );
    }
}

#[test]
fn setup_worktrunk_defaults_match_effective_behavior_and_keep_inheritance_live() {
    use std::os::unix::fs::PermissionsExt;

    let bin = tempfile::tempdir().unwrap();
    let executable = bin.path().join("wt");
    // A deterministic backend makes the post-setup runtime choice observable without a WT install.
    std::fs::write(
        &executable,
        r#"#!/bin/sh
set -eu
if [ "$1" = --version ]; then echo 'wt fixture'; exit 0; fi
[ "$1" = remove ] || exit 91
if [ "$2" = --help ]; then echo '--no-delete-branch'; exit 0; fi
case " $* " in *' --no-delete-branch '*) ;; *) exit 92;; esac
echo called > wt-used
git worktree remove linked
"#,
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (configured, section, explicit, default) in [
        (false, false, None, false),
        (false, true, None, true),
        (true, false, None, false),
        (true, true, None, true),
        (true, true, Some(false), false),
        (true, false, Some(true), true),
    ] {
        for change in [false, true] {
            let dir = init_repo();
            let source = dir.path().join("global.config");
            let mut content = String::new();
            if configured {
                content.push_str("[wipe]\nprotected = main\n");
            }
            if let Some(value) = explicit {
                content.push_str(&format!("worktrunk = {value}\n"));
            }
            if section {
                content.push_str("[worktrunk]\nfixture = true\n");
            }
            std::fs::write(&source, &content).unwrap();
            let environment = [("GIT_CONFIG_GLOBAL", source.as_path())];
            let mut session = Session::start_configured(
                &dir,
                &["setup", "--no-color"],
                30,
                140,
                Some(bin.path()),
                &environment,
            );
            session.expect("Which branches should be protected from deletion?");
            session.send(b"\r");
            session.expect("Additional patterns to protect");
            session.send(b"\r");
            session.expect("Branch patterns to ignore entirely");
            session.send(b"\r");
            session.expect("Worktrunk detected:");
            if change {
                // Confirm's left/right buttons select Yes/No independently of the default.
                session.send(if default { b"\x1b[C\r" } else { b"\x1b[D\r" });
            } else {
                session.send(b"\r");
            }
            session.finish(true);
            let expected = if change { Some(!default) } else { explicit };
            let local = git(&dir, &["config", "--local", "--no-includes", "--list"]);
            if change {
                assert!(
                    local.contains(&format!("wipe.worktrunk={}", !default)),
                    "{local}"
                );
            } else {
                assert!(!local.contains("wipe.worktrunk="), "{local}");
            }
            let mut command = std::process::Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
            let output = command
                .current_dir(dir.path())
                .env("GIT_CONFIG_GLOBAL", &source)
                .args(["config", "list", "--json"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let config: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(config["worktrunk"], serde_json::json!(expected));
            assert_eq!(std::fs::read_to_string(&source).unwrap(), content);
            // Exercise resolve_worktrunk through actual cleanup, not a duplicate of its formula.
            git(&dir, &["branch", "topic"]);
            git(&dir, &["worktree", "add", "linked", "topic"]);
            let paths = std::iter::once(bin.path().to_path_buf())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))
                .collect::<Vec<_>>();
            let output = std::process::Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
                .current_dir(dir.path())
                .env("GIT_CONFIG_GLOBAL", &source)
                .env("PATH", std::env::join_paths(paths).unwrap())
                .args([
                    "--yes",
                    "--local-only",
                    "--no-fetch",
                    "--no-pull",
                    "--no-check-busy",
                    "--json",
                ])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                dir.path().join("wt-used").exists(),
                if change { !default } else { default }
            );
            assert!(!dir.path().join("linked").exists());
            assert!(git(&dir, &["branch", "--list", "topic"]).is_empty());
        }
    }
}

#[test]
fn setup_confirmation_buttons_support_arrow_navigation() {
    let dir = init_repo();
    configure(&dir);
    git(&dir, &["config", "wipe.forge", "false"]);
    git(
        &dir,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/example/example.git",
        ],
    );
    let mut session = Session::start(&dir, &["setup", "--no-color"]);
    session.expect("Which branches should be protected from deletion?");
    session.send(b"\r");
    session.expect("Additional patterns to protect");
    session.send(b"\r");
    session.expect("Branch patterns to ignore entirely");
    session.send(b"\r");
    session.expect("Which remotes should merged branches be deleted from?");
    session.send(b"\r");
    if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
        session.send(b"\r");
        session.expect("GitHub detected:");
    }
    session.expect("No");
    session.send(b"\x1b[D\r");
    session.finish(true);
    assert_eq!(git(&dir, &["config", "--get", "wipe.forge"]), "true\n");
}

#[test]
fn narrow_confirmations_keep_both_buttons_on_one_row() {
    for color in [true, false] {
        let dir = init_repo();
        configure(&dir);
        git(&dir, &["config", "wipe.forge", "false"]);
        git(
            &dir,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/example/example.git",
            ],
        );
        let mut args = vec!["setup"];
        if !color {
            args.push("--no-color");
        }
        let mut session = Session::start_with_size(&dir, &args, 30, 60);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        session.send(b"\r");
        session.expect("Branch patterns to ignore entirely");
        session.send(b"\r");
        session.expect("Which remotes should merged branches be deleted from?");
        session.send(b"\r");
        // Worktrunk is optional on developer machines; accept its default if detected.
        if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
            session.send(b"\r");
            session.expect("GitHub detected:");
        }
        session.expect_screen("the wrapped confirmation pair", |screen| {
            screen
                .rows(0, 60)
                .any(|row| row.contains("Yes") && row.contains("No"))
        });
        let terminal = session.terminal();
        let rows: Vec<_> = terminal.screen().rows(0, 60).collect();
        let question = rows
            .iter()
            .position(|row| row.contains("GitHub detected:"))
            .unwrap();
        let buttons = rows
            .iter()
            .position(|row| row.contains("Yes") && row.contains("No"))
            .unwrap();
        assert_eq!(buttons, question + 1, "{}", session.screen());
        session.send(b"\x1b[D\r");
        session.finish(true);
        assert_eq!(git(&dir, &["config", "--get", "wipe.forge"]), "true\n");
        if !color {
            assert!(!session.text().contains("\x1b[32m"));
        }
    }
}

#[test]
fn completed_progress_retains_every_result_when_the_group_exceeds_terminal_height() {
    let dir = init_repo();
    configure(&dir);
    for index in 0..9 {
        git(
            &dir,
            &[
                "remote",
                "add",
                &format!("remote-{index}"),
                dir.path().to_str().unwrap(),
            ],
        );
    }
    let mut session = Session::start_with_rows(
        &dir,
        &[
            "--yes",
            "--no-pull",
            "--local-only",
            "--no-worktrunk",
            "--no-color",
        ],
        6,
    );
    session.finish(true);
    // Ordinary final lines must survive in scrollback even when live rows were clipped.
    let mut expected = String::from("✔ Fetched and pruned 9 remote(s):\n");
    for index in 0..9 {
        expected.push_str(&format!("  ✔ remote-{index} updated\n"));
    }
    assert!(
        session.text().replace("\r\n", "\n").contains(&expected),
        "{}",
        session.text()
    );
}

#[test]
fn terminal_verbose_and_json_modes_do_not_animate_fetch_or_pull() {
    let dir = init_repo();
    configure(&dir);
    git(
        &dir,
        &["remote", "add", "origin", dir.path().to_str().unwrap()],
    );
    git(&dir, &["fetch", "origin"]);
    git(&dir, &["branch", "--set-upstream-to=origin/main", "main"]);
    for mode in ["--verbose", "--json"] {
        let mut session = Session::start(
            &dir,
            &[
                "--yes",
                "--local-only",
                "--no-worktrunk",
                "--no-color",
                mode,
            ],
        );
        session.finish(true);
        let transcript = session.text();
        assert!(!transcript.contains("Fetching and pruning"), "{transcript}");
        assert!(!transcript.contains("Pulling"), "{transcript}");
        if mode == "--json" {
            let document: serde_json::Value = serde_json::from_str(&transcript).unwrap();
            assert_eq!(document["fetch"]["remotes"][0]["status"], "updated");
            assert_eq!(document["pull"]["branches"][0]["status"], "updated");
        } else {
            assert_eq!(
                transcript
                    .matches("Fetched and pruned 1 remote(s):")
                    .count(),
                1,
                "{transcript}"
            );
            assert_eq!(
                transcript.matches("Pulled 1 target branch(es):").count(),
                1,
                "{transcript}"
            );
            assert!(transcript.contains("$ git "), "{transcript}");
        }
    }
}

#[test]
fn cancelling_the_forge_question_does_not_save_partial_setup() {
    for cancel in [b"\x1b", b"\x03"] {
        for configured in [false, true] {
            let dir = init_repo();
            if configured {
                configure(&dir);
                git(&dir, &["config", "wipe.forge", "true"]);
            }
            git(
                &dir,
                &[
                    "remote",
                    "add",
                    "origin",
                    "https://github.com/example/example.git",
                ],
            );
            let path = dir.path().join(".git/config");
            let before = std::fs::read(&path).unwrap();
            let mut session = Session::start(&dir, &["setup", "--no-color"]);
            session.expect("Which branches should be protected from deletion?");
            session.send(b"\r");
            session.expect("Additional patterns to protect");
            session.send(b"release/*\r");
            session.expect("Branch patterns to ignore entirely");
            session.send(b"\r");
            session.expect("Which remotes should merged branches be deleted from?");
            session.send(b"\r");
            if session.expect_one_of(&["Worktrunk detected:", "GitHub detected:"]) == 0 {
                session.send(b"\r");
                session.expect("GitHub detected:");
            }
            session.send(cancel);
            session.finish(false);
            assert!(session.text().contains("Cancelled."), "{}", session.text());
            assert!(!session.text().contains("Configuration saved"));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
    }
}

#[test]
fn cancelling_text_input_does_not_save_partial_setup() {
    for cancel in [b"\x1b", b"\x03"] {
        let dir = init_repo();
        let mut session = Session::start(&dir, &["setup", "--no-color"]);
        session.expect("Which branches should be protected from deletion?");
        session.send(b"\r");
        session.expect("Additional patterns to protect");
        session.expect("Comma-separated, e.g. release/*");
        session.send(cancel);
        session.finish(false);
        assert!(session.text().contains("Cancelled."), "{}", session.text());
        let output = std::process::Command::new("git")
            .current_dir(dir.path())
            .args(["config", "--get-regexp", "^wipe\\."])
            .output()
            .unwrap();
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn interrupting_a_spinner_uses_normal_process_signal_handling() {
    let dir = init_repo();
    configure(&dir);
    git(
        &dir,
        &["remote", "add", "slow", dir.path().to_str().unwrap()],
    );
    // A local upload-pack delay holds fetch open without contacting a real remote.
    git(
        &dir,
        &["config", "remote.slow.uploadpack", "sh -c 'sleep 30'"],
    );
    let mut session = Session::start(
        &dir,
        &["--yes", "--no-pull", "--no-worktrunk", "--no-color"],
    );
    session.expect("Fetching and pruning 1 remote(s):");
    session.expect("  - slow");
    let screen = session.screen();
    assert!(
        screen.contains("Fetching and pruning 1 remote(s):\n  - slow"),
        "{screen}"
    );
    // Progress deliberately uses normal signal handling rather than a raw-key reader.
    session.write_keys(b"\x03");
    let status = session.finish(false);
    assert!(status.signal().is_some(), "{status}: {}", session.text());
    assert!(!session.text().contains("Cancelled."));
    assert_eq!(git_branches(&dir), ["main"]);
}
