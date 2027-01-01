//! Integration tests exercising the compiled binary end-to-end via `assert_cmd`.
//!
//! These cover the `main.rs` entry point, `handle_config_command`, and
//! `handle_clean` — code paths that are unreachable from unit tests.

use assert_cmd::Command;
use predicates::prelude::*;
use std::process::Command as StdCommand;
use tempfile::TempDir;

mod common;
use common::{
    add_branches, add_merged_worktree, configure, git_branches, init_repo,
    init_repo_with_worktree_config,
};

// ── CLI basics ───────────────────────────────────────────────────────

/// Configured commands run through `sh`, which is not assumed on other platforms.
#[cfg(not(unix))]
fn use_worktree_command(_dir: &TempDir) {}

/// Replace `git worktree remove` with an equivalent shell command.
///
/// Lets a test cover the configured-command path with only Git installed. The
/// command also exercises what git-wipe promises: the path and the force
/// decision arrive as environment variables.
#[cfg(unix)]
fn use_worktree_command(dir: &TempDir) {
    assert!(
        StdCommand::new("git")
            .args([
                "config",
                "wipe.deleteWorktree",
                "git worktree remove ${GIT_WIPE_FORCE:+--force} \"$GIT_WIPE_WORKTREE\"",
            ])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
}

#[cfg(unix)]
#[test]
fn cleanup_without_worktree_removal_never_runs_the_configured_worktree_command() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);
    let wt = add_merged_worktree(&dir, "feature/checkout", "checkout");
    // Keep this checkout out of branch deletion while exercising both cleanup modes.
    for (key, value) in [
        ("branch.feature/checkout.wipe-protected", "true"),
        // A command that fails if it runs: only a mode that removes worktrees may reach it.
        ("wipe.deleteWorktree", "echo cannot remove >&2; exit 1"),
    ] {
        assert!(
            StdCommand::new("git")
                .args(["config", key, value])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
    }
    let run = |extra: &[&str]| {
        let mut cmd = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
        cmd.current_dir(dir.path())
            .args(["--json", "--no-fetch", "--no-pull"])
            .args(extra);
        cmd
    };
    for mode in ["--remote-only", "--no-worktrees"] {
        let output = run(&[mode]).assert().success().get_output().clone();
        let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(doc["errors"], serde_json::json!([]), "{doc}");
        assert!(wt.exists(), "{mode} must preserve worktrees");
        assert_eq!(
            git_branches(&dir).contains(&"feature/done".into()),
            mode == "--remote-only",
            "{doc}"
        );
    }
    // Prove that the fixture would reject an operation that does remove worktrees.
    assert!(
        StdCommand::new("git")
            .args([
                "config",
                "--unset",
                "branch.feature/checkout.wipe-protected"
            ])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let output = run(&[]).assert().get_output().clone();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("cannot remove"), "{text}");
    assert!(wt.exists());
}

#[test]
fn delete_commands_are_configured_in_any_case_and_must_not_be_empty() {
    let dir = init_repo();
    configure(&dir);
    for (key, target) in [
        ("deleteWorktree", "wipe.deleteworktree"),
        ("DELETEBRANCH", "wipe.deletebranch"),
    ] {
        let doc = json_output(&dir, &["config", "set", key, "echo hi", "--json"]);
        assert_eq!(doc["target"], target, "{doc}");
    }
    let list = json_output(&dir, &["config", "list", "--json"]);
    assert_eq!(list["delete_worktree"], "echo hi", "{list}");
    assert_eq!(list["delete_branch"], "echo hi", "{list}");
    Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir.path())
        .args(["config", "set", "deleteWorktree", "  "])
        .assert()
        .failure()
        .stderr(predicate::str::contains("use a shell command"));
}

#[test]
fn hook_settings_are_configured_in_any_case_and_must_not_be_empty() {
    let dir = init_repo();
    configure(&dir);
    for (key, target, field) in [
        (
            "beforeDeleteWorktree",
            "wipe.beforedeleteworktree",
            "before_delete_worktree",
        ),
        (
            "AFTERDELETEWORKTREE",
            "wipe.afterdeleteworktree",
            "after_delete_worktree",
        ),
        (
            "beforeDeleteBranch",
            "wipe.beforedeletebranch",
            "before_delete_branch",
        ),
        (
            "afterDeleteBranch",
            "wipe.afterdeletebranch",
            "after_delete_branch",
        ),
    ] {
        let doc = json_output(&dir, &["config", "set", key, "echo hi", "--json"]);
        assert_eq!(doc["target"], target, "{doc}");
        let list = json_output(&dir, &["config", "list", "--json"]);
        assert_eq!(list[field], "echo hi", "{list}");
        Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
            .current_dir(dir.path())
            .args(["config", "set", key, "  "])
            .assert()
            .failure()
            .stderr(predicate::str::contains("use a shell command"));
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
mod busy_worktrees {
    use super::*;
    use std::path::Path;

    struct LiveChild(std::process::Child);
    impl Drop for LiveChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn sleep_at(path: &Path) -> LiveChild {
        // Successful spawn waits for exec, which happens after the child's chdir.
        LiveChild(
            StdCommand::new("sleep")
                .arg("120")
                .current_dir(path)
                .spawn()
                .unwrap(),
        )
    }

    fn cleanup(dir: &TempDir, extra: &[&str]) -> serde_json::Value {
        let mut args = vec!["--json", "--no-fetch", "--no-pull", "--local-only"];
        args.extend_from_slice(extra);
        json_output(dir, &args)
    }

    fn has_busy(doc: &serde_json::Value) -> bool {
        doc["entries"].as_array().unwrap().iter().any(|row| {
            row["status"]
                .as_array()
                .unwrap()
                .iter()
                .any(|flag| flag == "busy")
        })
    }

    #[test]
    fn unusual_worktree_paths_keep_busy_guards_locks_and_removal_on_the_exact_path() {
        // Both the built-in removal and a configured command must keep the exact path,
        // which here includes a newline that only an environment variable carries intact.
        for custom in [false, true] {
            for orphan in [false, true] {
                let dir = init_repo();
                configure(&dir);
                if custom {
                    use_worktree_command(&dir);
                }
                let wt = add_merged_worktree(
                    &dir,
                    "feature/weird",
                    " space \"quote\"\ttab-é\nnewline \n",
                )
                // Git reports physical paths on macOS, where /var aliases /private/var.
                .canonicalize()
                .unwrap();
                if orphan {
                    assert!(
                        StdCommand::new("git")
                            .args(["update-ref", "-d", "refs/heads/feature/weird"])
                            .current_dir(dir.path())
                            .status()
                            .unwrap()
                            .success()
                    );
                }
                let child = sleep_at(&wt);
                let reason = format!("pid {}\nmultiline\tlock", common::DEAD_PID);
                assert!(
                    StdCommand::new("git")
                        .args(["worktree", "lock", "--reason", &reason])
                        .arg(&wt)
                        .current_dir(dir.path())
                        .status()
                        .unwrap()
                        .success()
                );
                let doc = cleanup(&dir, &[]);
                assert_eq!(
                    doc["local"]["worktrees"][0]["path"],
                    wt.to_str().unwrap(),
                    "{doc}"
                );
                assert_eq!(doc["local"]["worktrees"][0]["status"], "busy", "{doc}");
                assert!(wt.exists());
                drop(child);
                let preview = cleanup(&dir, &["--dry-run"]);
                assert_eq!(
                    preview["local"]["worktrees"][0]["status"], "dry_run",
                    "{preview}"
                );
                assert!(wt.exists());
                let removed = cleanup(&dir, &[]);
                assert_eq!(
                    removed["local"]["worktrees"][0]["path"],
                    wt.to_str().unwrap(),
                    "{removed}"
                );
                assert_eq!(
                    removed["local"]["worktrees"][0]["status"], "removed",
                    "{removed}"
                );
                assert!(!wt.exists());
                assert!(!git_branches(&dir).contains(&"feature/weird".into()));
            }
        }
    }

    #[test]
    fn busy_worktrees_survive_yes_json_and_dry_run_until_explicit_force() {
        for custom in [false, true] {
            let dir = init_repo();
            configure(&dir);
            if custom {
                use_worktree_command(&dir);
            }
            let wt = add_merged_worktree(&dir, "feature/busy", "busy");
            let child = sleep_at(&wt);
            let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
                .current_dir(dir.path())
                .args([
                    "-y",
                    "--no-fetch",
                    "--no-pull",
                    "--local-only",
                    "--no-color",
                ])
                .assert()
                .success()
                .get_output()
                .clone();
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                text.contains(&child.0.id().to_string()) && text.contains("sleep"),
                "{text}"
            );
            for extra in [vec![], vec!["--dry-run"]] {
                let doc = cleanup(&dir, &extra);
                assert_eq!(doc["local"]["worktrees"][0]["status"], "busy", "{doc}");
                assert!(wt.exists());
                assert!(git_branches(&dir).contains(&"feature/busy".to_string()));
            }
            for (flag, value, expected) in [
                ("--min-age", "1w", "too_young"),
                ("--min-size", "2G", "too_small"),
            ] {
                let doc = cleanup(&dir, &["--force", flag, value]);
                assert_eq!(doc["local"]["worktrees"][0]["status"], expected, "{doc}");
                assert!(wt.exists());
            }
            let doc = cleanup(&dir, &["--force"]);
            assert!(!wt.exists(), "{doc}");
        }
    }

    #[test]
    fn busy_status_obeys_configuration_and_last_cli_flag_without_hiding_rows() {
        let dir = init_repo();
        configure(&dir);
        let wt = add_merged_worktree(&dir, "feature/busy", "busy");
        let nested = wt.join("nested");
        std::fs::create_dir(&nested).unwrap();
        let _child = sleep_at(&nested);
        let doc = json_output(&dir, &["status", "--json"]);
        assert!(has_busy(&doc));
        assert_eq!(doc["version"], 1);
        let count = doc["entries"].as_array().unwrap().len();
        json_output(&dir, &["config", "set", "checkbusy", "false", "--json"]);
        let listed = json_output(&dir, &["config", "list", "--json"]);
        assert_eq!(listed["check_busy"], false);
        for (args, expected) in [
            (vec!["status", "--json"], false),
            (vec!["--check-busy", "status", "--json"], true),
            (
                vec!["status", "--json", "--no-check-busy", "--check-busy"],
                true,
            ),
            (
                vec!["--check-busy", "list", "--json", "--no-check-busy"],
                false,
            ),
        ] {
            let doc = json_output(&dir, &args);
            assert_eq!(has_busy(&doc), expected, "{args:?}: {doc}");
            assert_eq!(doc["entries"].as_array().unwrap().len(), count);
        }
        assert_eq!(
            cleanup(&dir, &["--check-busy"])["local"]["worktrees"][0]["status"],
            "busy"
        );
        let doc = cleanup(&dir, &[]);
        assert!(!wt.exists(), "{doc}");
    }

    #[test]
    fn no_check_busy_restores_removal_even_with_a_live_process() {
        let dir = init_repo();
        configure(&dir);
        let wt = add_merged_worktree(&dir, "feature/busy", "busy");
        let _child = sleep_at(&wt);
        let doc = cleanup(&dir, &["--no-check-busy"]);
        assert!(!wt.exists(), "{doc}");
    }

    #[test]
    fn busy_stale_locks_are_not_mutated_and_force_still_respects_real_locks() {
        let dir = init_repo();
        configure(&dir);
        let wt = add_merged_worktree(&dir, "feature/busy", "busy");
        let _child = sleep_at(&wt);
        let reason = format!("pid {}", common::DEAD_PID);
        assert!(
            StdCommand::new("git")
                .args(["worktree", "lock", "--reason", &reason])
                .arg(&wt)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        let doc = cleanup(&dir, &[]);
        assert_eq!(doc["local"]["worktrees"][0]["status"], "busy", "{doc}");
        assert!(doc["local"]["worktrees"][0].get("stale_lock").is_none());
        let locks = StdCommand::new("git")
            .args(["worktree", "list", "--porcelain"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&locks.stdout).contains(&reason));
        assert!(
            StdCommand::new("git")
                .args(["worktree", "unlock"])
                .arg(&wt)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        assert!(
            StdCommand::new("git")
                .args(["worktree", "lock"])
                .arg(&wt)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            cleanup(&dir, &["--force"])["local"]["worktrees"][0]["status"],
            "locked"
        );
        assert!(wt.exists());
    }

    #[test]
    fn busy_orphans_are_preserved() {
        let dir = init_repo();
        configure(&dir);
        let wt = add_merged_worktree(&dir, "feature/busy", "busy");
        let _child = sleep_at(&wt);
        assert!(
            StdCommand::new("git")
                .args(["update-ref", "-d", "refs/heads/feature/busy"])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        let doc = cleanup(&dir, &[]);
        assert_eq!(doc["local"]["worktrees"][0]["status"], "busy", "{doc}");
        assert_eq!(doc["local"]["worktrees"][0]["kind"], "orphan");
        assert!(wt.exists());
    }

    #[test]
    fn busy_skip_notices_color_the_path_without_quotes() {
        let dir = init_repo();
        configure(&dir);
        // Git reports canonical paths, including macOS's /var -> /private/var alias.
        let wt = add_merged_worktree(&dir, "feature/busy", "busy-é")
            .canonicalize()
            .unwrap();
        let child = sleep_at(&wt);
        for no_color in [false, true] {
            let mut args = vec![
                "--yes",
                "--check-busy",
                "--local-only",
                "--no-fetch",
                "--no-pull",
            ];
            if no_color {
                args.push("--no-color");
            }
            let (success, text) = output_in_terminal(dir.path(), &args, &[("FORCE_COLOR", "1")]);
            assert!(success, "{text:?}");
            let plain = console::strip_ansi_codes(&text);
            assert!(
                plain.contains(&format!(
                    "Skipping busy worktree {}: pid {} (sleep)",
                    wt.display(),
                    child.0.id()
                )),
                "{plain}"
            );
            assert_eq!(
                text.contains(&format!("\x1b[36m{}\x1b[0m", wt.display())),
                !no_color,
                "{text:?}"
            );
            assert!(wt.exists());
            assert!(git_branches(&dir).contains(&"feature/busy".to_string()));
        }
    }

    #[test]
    fn running_inside_a_worktree_and_idle_shells_do_not_pin_it() {
        let dir = init_repo();
        configure(&dir);
        let wt = add_merged_worktree(&dir, "feature/busy", "busy");
        let _shell = LiveChild(
            StdCommand::new("sh")
                .arg("-i")
                .current_dir(&wt)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        assert!(!has_busy(&json_output_at(&wt, &["status", "--json"])));
        let doc = cleanup(&dir, &[]);
        assert!(!wt.exists(), "{doc}");
    }
}

// Unix PTYs preserve stream bytes; ConPTY adds its own screen-control styling,
// which cannot establish whether the binary itself emitted ANSI under --no-color.
#[cfg(unix)]
fn output_in_terminal(
    dir: &std::path::Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> (bool, String) {
    use std::io::Read;

    let pair = portable_pty::native_pty_system()
        .openpty(portable_pty::PtySize::default())
        .unwrap();
    let mut command = portable_pty::CommandBuilder::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
    command.cwd(dir);
    command.args(args);
    // Each child owns its color policy, independent of the developer's shell
    // and console's process-wide capability cache.
    // Clap treats CI terminals as color-capable even when TERM is dumb.
    for key in [
        "NO_COLOR",
        "FORCE_COLOR",
        "CLICOLOR",
        "CLICOLOR_FORCE",
        "CI",
    ] {
        command.env_remove(key);
    }
    command.env("TERM", "xterm-256color");
    for (key, value) in env {
        command.env(key, value);
    }
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut child = pair.slave.spawn_command(command).unwrap();
    // Keeping a slave open in the parent would prevent EOF after child exit.
    drop(pair.slave);
    let mut output = String::new();
    // Drain before waiting so a full PTY buffer cannot block child termination.
    reader.read_to_string(&mut output).unwrap();
    let success = child.wait().unwrap().success();
    (success, output.replace("\r\n", "\n"))
}

/// How a fatal report shows `value` in `text`: without color, only backticks tell it apart.
#[cfg(unix)]
fn reported(text: &str, value: &str, colored: bool) -> String {
    if colored {
        text.to_string()
    } else {
        text.replace(value, &format!("`{value}`"))
    }
}

#[test]
fn redirected_fatal_reports_separate_the_advice_and_do_not_wrap() {
    let dir = init_repo();
    configure(&dir);
    // Longer than the 80 columns assumed when there is no terminal.
    let remote = format!("{} missing", "long name ".repeat(10));
    let args = ["--remote", &remote];
    let (output, streams) = captured(dir.path(), &args, &[]);
    assert!(!output.status.success());
    assert_eq!(streams, [false, false]);
    let text = String::from_utf8(output.stderr).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(
        lines[0].ends_with(&format!("unknown remote `{remote}`")),
        "{text}"
    );
    assert_eq!(
        lines[1],
        "  help: run `git remote` to list available remotes"
    );

    for (option, env, colored) in [
        ("--color", ("NO_COLOR", "1"), true),
        ("--no-color", ("FORCE_COLOR", "1"), false),
    ] {
        let (output, streams) = captured(dir.path(), &["--remote", "missing", option], &[env]);
        assert!(!output.status.success());
        assert_eq!(streams, [false, colored], "{output:?}");
    }
}

#[test]
#[cfg(unix)]
fn diagnostics_keep_their_colors_when_only_stderr_is_a_terminal() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let dir = init_repo();
    configure(&dir);
    for (args, value, expected, succeeds) in [
        (
            vec!["config", "set", "jobs", "invalid"],
            "invalid",
            "invalid is not a number",
            false,
        ),
        (
            vec!["--remote", "missing"],
            "missing",
            "unknown remote missing",
            false,
        ),
    ] {
        for no_color in [false, true] {
            let pty = nix::pty::openpty(None, None).unwrap();
            let mut reader = BufReader::new(std::fs::File::from(pty.master));
            // macOS can discard unread output when the last slave closes; retain our own handle.
            let mut slave = std::fs::File::from(pty.slave);
            let mut command = StdCommand::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
            command
                .current_dir(dir.path())
                .args(&args)
                .stderr(Stdio::from(slave.try_clone().unwrap()));
            if no_color {
                command.arg("--no-color");
            }
            for key in [
                "NO_COLOR",
                "FORCE_COLOR",
                "CLICOLOR",
                "CLICOLOR_FORCE",
                "CI",
            ] {
                command.env_remove(key);
            }
            command.env("TERM", "xterm-256color");
            // output() pipes stdout while the diagnostic stream retains its own terminal.
            let output = command.output().unwrap();
            drop(command);
            assert_eq!(output.status.success(), succeeds);
            assert!(output.stdout.is_empty());
            // An explicit terminator lets us drain the short diagnostic without closing the slave.
            slave.write_all(b"\0").unwrap();
            let mut bytes = Vec::new();
            reader.read_until(0, &mut bytes).unwrap();
            assert_eq!(bytes.pop(), Some(0));
            let text = String::from_utf8(bytes).unwrap();
            let expected = reported(expected, value, !no_color);
            assert!(
                console::strip_ansi_codes(&text).contains(&expected),
                "{text:?}"
            );
            assert_eq!(
                text.contains(&format!("\x1b[36m{value}\x1b[0m")),
                !no_color,
                "{text:?}"
            );
        }
    }
}

#[test]
#[cfg(unix)]
fn fatal_reports_color_values_or_quote_them_and_keep_json_plain() {
    let dir = init_repo();
    configure(&dir);
    for (args, value, expected) in [
        (
            vec!["config", "set", "unknown-setting", "true"],
            "unknown-setting",
            "unknown configuration key unknown-setting",
        ),
        (
            vec!["config", "set", "branch.main.unknown", "true"],
            "branch.main.unknown",
            "unknown branch key branch.main.unknown",
        ),
        (
            vec!["config", "set", "jobs", "not-a-number"],
            "not-a-number",
            "not-a-number is not a number",
        ),
        (
            vec!["config", "set", "checkbusy", "not-a-boolean"],
            "not-a-boolean",
            "not-a-boolean is not a boolean",
        ),
        (
            vec!["--remote", "missing"],
            "missing",
            "unknown remote missing",
        ),
        (
            vec![
                "--forge-repo",
                "not-a-repository",
                "--forge=auto",
                "--no-fetch",
                "--no-pull",
            ],
            "not-a-repository",
            "invalid forge repository not-a-repository",
        ),
    ] {
        for no_color in [false, true] {
            let mut args = args.clone();
            if no_color {
                args.push("--no-color");
            }
            let (success, text) = output_in_terminal(dir.path(), &args, &[("FORCE_COLOR", "1")]);
            assert!(!success, "{args:?}: {text:?}");
            let plain = console::strip_ansi_codes(&text);
            let expected = reported(expected, value, !no_color);
            assert!(plain.contains(&expected), "{args:?}: {plain}");
            assert!(!plain.contains(&format!("'{value}'")), "{plain}");
            assert_eq!(
                text.contains(&format!("\x1b[36m{value}\x1b[0m")),
                !no_color,
                "{args:?}: {text:?}"
            );
            if no_color {
                assert!(!text.contains('\x1b'), "{text:?}");
            }
        }
        let mut json_args = args;
        json_args.push("--json");
        let (success, text) = output_in_terminal(dir.path(), &json_args, &[("FORCE_COLOR", "1")]);
        assert!(!success, "{text:?}");
        let plain = console::strip_ansi_codes(&text);
        let doc: serde_json::Value = serde_json::from_str(&plain).unwrap();
        // Escaped ANSI sequences survive JSON parsing, unlike the document's syntax colors.
        let serialized = doc.to_string();
        assert!(!serialized.contains("\\u001b"), "{doc}");
        assert_eq!(doc["status"], "error", "{doc}");
    }
}

#[test]
#[cfg(unix)]
fn shared_worktree_warnings_color_only_terminal_output() {
    let dir = init_repo();
    configure(&dir);
    // Compare against Git's canonical spelling of temporary paths on macOS too.
    let wt = add_merged_worktree(&dir, "feature/broken-index", "broken-index-é")
        .canonicalize()
        .unwrap();
    let index = StdCommand::new("git")
        .args(["rev-parse", "--git-path", "index"])
        .current_dir(&wt)
        .output()
        .unwrap();
    assert!(index.status.success());
    std::fs::write(
        String::from_utf8(index.stdout).unwrap().trim(),
        "broken index",
    )
    .unwrap();
    for command in [
        vec!["status"],
        vec![
            "--yes",
            "--dry-run",
            "--local-only",
            "--no-fetch",
            "--no-pull",
        ],
    ] {
        let (success, text) = output_in_terminal(dir.path(), &command, &[("FORCE_COLOR", "1")]);
        assert!(success, "{text:?}");
        assert!(
            text.contains(&format!("\x1b[36m{}\x1b[0m", wt.display())),
            "{text:?}"
        );
        let mut args = command;
        args.push("--json");
        let (success, text) = output_in_terminal(dir.path(), &args, &[("FORCE_COLOR", "1")]);
        assert!(success, "{text:?}");
        let plain = console::strip_ansi_codes(&text);
        let doc: serde_json::Value = serde_json::from_str(&plain).unwrap();
        let warnings = doc["warnings"].as_array().unwrap();
        assert!(
            warnings
                .iter()
                .any(|w| w.as_str().unwrap().contains("Could not check")),
            "{doc}"
        );
        for warning in warnings {
            assert!(!warning.as_str().unwrap().contains('\x1b'), "{warning}");
            assert!(
                !warning
                    .as_str()
                    .unwrap()
                    .contains(&format!("'{}'", wt.display())),
                "{warning}"
            );
        }
    }
}

#[test]
#[cfg(unix)]
fn failed_fetches_color_the_target_red_without_quotes() {
    let dir = init_repo();
    configure(&dir);
    let remote = StdCommand::new("git")
        .args(["remote", "add", "broken"])
        .arg(dir.path().join("missing-remote"))
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(remote.status.success());
    for no_color in [false, true] {
        let mut args = vec!["--yes", "--remote-only", "--no-pull"];
        if no_color {
            args.push("--no-color");
        }
        let (success, text) = output_in_terminal(dir.path(), &args, &[("FORCE_COLOR", "1")]);
        assert!(success, "{text:?}");
        let plain = console::strip_ansi_codes(&text);
        assert!(plain.contains("Failed to fetch from broken:"), "{plain}");
        assert_eq!(
            text.contains("\x1b[31mbroken\x1b[0m"),
            !no_color,
            "{text:?}"
        );
    }
}

#[test]
#[cfg(unix)]
fn terminal_help_is_colored_and_respects_color_opt_outs() {
    let dir = TempDir::new().unwrap();
    for args in [
        vec!["--help"],
        vec!["-h"],
        vec!["setup", "--help"],
        vec!["config", "--help"],
        vec!["config", "set", "--help"],
        vec!["help", "config"],
    ] {
        for (env, colored) in [
            (vec![], true),
            (vec![("NO_COLOR", "1")], false),
            (vec![("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")], false),
            (vec![("NO_COLOR", ""), ("CLICOLOR_FORCE", "1")], true),
            (vec![("TERM", "dumb")], false),
        ] {
            let (success, output) = output_in_terminal(dir.path(), &args, &env);
            assert!(success, "{args:?}: {output}");
            assert!(output.contains("Usage:"), "{output}");
            assert_eq!(
                output.contains('\x1b'),
                colored,
                "{args:?}, {env:?}: {output:?}"
            );
        }
        for before in [false, true] {
            // Clap's generated `help` command accepts a command path, not flags.
            if args[0] == "help" && !before {
                continue;
            }
            let mut args = args.clone();
            args.insert(if before { 0 } else { args.len() }, "--no-color");
            let (success, output) =
                output_in_terminal(dir.path(), &args, &[("CLICOLOR_FORCE", "1")]);
            assert!(success, "{args:?}: {output}");
            assert!(!output.contains('\x1b'), "{args:?}: {output:?}");
        }
    }
    let (success, output) = output_in_terminal(
        dir.path(),
        &["config", "set", "--help", "--", "--no-color"],
        &[],
    );
    assert!(success, "{output}");
    assert!(output.contains('\x1b'), "{output:?}");
}

#[test]
fn piped_help_is_plain_and_keeps_the_same_content() {
    for args in [
        vec!["--help"],
        vec!["config", "--help"],
        vec!["setup", "-h"],
    ] {
        let output = Command::cargo_bin("git-wipe")
            .unwrap()
            .args(args)
            .env_remove("NO_COLOR")
            .env_remove("FORCE_COLOR")
            .env_remove("CLICOLOR_FORCE")
            .env("TERM", "xterm-256color")
            .output()
            .unwrap();
        assert!(output.status.success());
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains("Usage:"));
        assert!(!text.contains('\x1b'), "{text:?}");
        assert!(output.stderr.is_empty());
    }
}

#[test]
#[cfg(unix)]
fn terminal_json_is_pretty_and_respects_color_overrides() {
    let dir = init_repo();
    for (args, env, colored) in [
        (
            vec!["config", "list", "--json"],
            vec![("FORCE_COLOR", "1")],
            true,
        ),
        (
            vec!["config", "list", "--json"],
            vec![("NO_COLOR", "1"), ("FORCE_COLOR", "1")],
            false,
        ),
        (
            vec!["config", "list", "--json"],
            vec![("NO_COLOR", ""), ("FORCE_COLOR", "1")],
            true,
        ),
        (
            vec!["config", "list", "--json", "--color"],
            vec![("NO_COLOR", "1")],
            true,
        ),
        (
            vec!["config", "list", "--json", "--no-color"],
            vec![("FORCE_COLOR", "1")],
            false,
        ),
        (
            vec!["config", "list", "--json"],
            vec![("TERM", "dumb")],
            false,
        ),
        (vec!["config", "list", "--json"], vec![], true),
    ] {
        let (success, output) = output_in_terminal(dir.path(), &args, &env);
        assert!(success, "{output}");
        assert_eq!(
            output.contains('\x1b'),
            colored,
            "{args:?}, {env:?}: {output:?}"
        );
        let plain = console::strip_ansi_codes(&output);
        let value: serde_json::Value = serde_json::from_str(&plain).unwrap();
        assert!(value.is_object());
        assert!(plain.starts_with("{\n  \""), "{plain}");
        assert!(plain.ends_with("\n}\n"), "{plain:?}");
    }
}

/// Run without a terminal, so that only an option or a variable can enable color.
fn captured(
    dir: &std::path::Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> (std::process::Output, [bool; 2]) {
    let output = StdCommand::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir)
        .args(args)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let colored = [&output.stdout, &output.stderr].map(|bytes| bytes.contains(&0x1b));
    (output, colored)
}

#[test]
fn piped_messages_follow_the_color_options_then_the_environment() {
    let dir = init_repo();
    configure(&dir);
    for (option, env, colored) in [
        (None, vec![], false),
        (None, vec![("FORCE_COLOR", "1")], true),
        (
            None,
            vec![("FORCE_COLOR", "0"), ("CLICOLOR_FORCE", "1")],
            false,
        ),
        (None, vec![("CLICOLOR_FORCE", "1")], true),
        (
            None,
            vec![("NO_COLOR", "1"), ("CLICOLOR_FORCE", "1")],
            false,
        ),
        (None, vec![("NO_COLOR", "1"), ("FORCE_COLOR", "1")], false),
        (None, vec![("NO_COLOR", ""), ("FORCE_COLOR", "1")], true),
        (Some("--color"), vec![("NO_COLOR", "1")], true),
        (
            Some("--no-color"),
            vec![("FORCE_COLOR", "1"), ("CLICOLOR_FORCE", "1")],
            false,
        ),
    ] {
        // Messages go to stderr, the inventory goes to stdout, and help is printed by clap.
        for (args, stream) in [
            (vec!["config", "list"], 1),
            (vec!["status"], 0),
            (vec!["--help"], 0),
        ] {
            let args: Vec<_> = args.into_iter().chain(option).collect();
            let (output, streams) = captured(dir.path(), &args, &env);
            assert!(output.status.success(), "{args:?}: {output:?}");
            assert_eq!(streams[stream], colored, "{args:?}, {env:?}: {output:?}");
        }
    }
}

#[test]
fn argument_errors_follow_the_color_options() {
    let dir = TempDir::new().unwrap();
    for (option, env, colored) in [
        ("--color", ("NO_COLOR", "1"), true),
        ("--no-color", ("FORCE_COLOR", "1"), false),
    ] {
        let (output, streams) = captured(dir.path(), &[option, "--unknown"], &[env]);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(streams, [false, colored], "{output:?}");
    }
    let (output, _) = captured(dir.path(), &["--color", "status", "--no-color"], &[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be used with"));
}

#[test]
#[cfg(unix)]
fn argument_errors_are_plain_in_a_file_when_only_stdout_is_a_terminal() {
    let dir = TempDir::new().unwrap();
    let pty = nix::pty::openpty(None, None).unwrap();
    let output = StdCommand::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir.path())
        .arg("--unknown")
        .env("TERM", "xterm-256color")
        .stdout(std::fs::File::from(pty.slave))
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(!output.stderr.is_empty());
    assert!(!output.stderr.contains(&0x1b), "{output:?}");
}

#[test]
#[cfg(unix)]
fn fatal_terminal_json_respects_the_explicit_color_override() {
    let dir = TempDir::new().unwrap();
    for no_color in [false, true] {
        let mut args = vec!["status", "--json"];
        if no_color {
            args.push("--no-color");
        }
        let (success, output) = output_in_terminal(dir.path(), &args, &[("FORCE_COLOR", "1")]);
        assert!(!success);
        assert_eq!(output.contains('\x1b'), !no_color);
        let plain = console::strip_ansi_codes(&output);
        let value: serde_json::Value = serde_json::from_str(&plain).unwrap();
        assert_eq!(value["status"], "error");
        assert!(plain.starts_with("{\n  \""), "{plain}");
        assert!(plain.ends_with("\n}\n"), "{plain:?}");
    }
}

#[test]
fn piped_and_redirected_json_stay_compact_even_with_forced_colors() {
    let dir = init_repo();
    let mut expected = None;
    for redirected in [false, true] {
        let mut command = StdCommand::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
        command
            .current_dir(dir.path())
            .args(["config", "set", "checkbusy", "false", "--json", "--color"])
            .env_remove("NO_COLOR")
            .env("FORCE_COLOR", "1")
            .env("CLICOLOR_FORCE", "1");
        let file = tempfile::tempfile().unwrap();
        if redirected {
            command.stdout(file.try_clone().unwrap());
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        let bytes = if redirected {
            use std::io::{Read, Seek};
            let mut file = file;
            file.rewind().unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            bytes
        } else {
            output.stdout
        };
        assert_eq!(bytes, b"{\"status\":\"success\",\"scope\":\"local\",\"action\":\"set\",\"target\":\"wipe.checkbusy\",\"value\":\"false\"}\n");
        assert!(!bytes.contains(&0x1b));
        if let Some(expected) = &expected {
            assert_eq!(&bytes, expected);
        }
        expected = Some(bytes);
    }
}

#[test]
fn orphan_protection_follows_recorded_names_while_an_eligible_orphan_is_removed() {
    let dir = init_repo();
    configure(&dir);
    for args in [
        vec!["config", "--add", "wipe.protected", "protected/*"],
        vec!["config", "branch.flag-protected.wipe-protected", "true"],
        vec!["config", "--add", "wipe.ignore", "ignored/*"],
        vec!["config", "branch.flag-ignored.wipe-ignored", "true"],
    ] {
        assert!(
            StdCommand::new("git")
                .args(args)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
    }
    let branches = [
        "protected/orphan",
        "flag-protected",
        "ignored/orphan",
        "flag-ignored",
        "eligible",
    ];
    let mut paths = Vec::new();
    for (index, branch) in branches.iter().enumerate() {
        let path = dir.path().join(format!("checkout-{index}"));
        // Identical checkouts isolate branch-name policy from content and merge status.
        assert!(
            StdCommand::new("git")
                .args(["worktree", "add", "-b", branch])
                .arg(&path)
                .arg("main")
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        assert!(
            StdCommand::new("git")
                .args(["update-ref", "-d", &format!("refs/heads/{branch}")])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
        paths.push(path);
    }
    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir.path())
        .args([
            "--json",
            "--force",
            "--no-fetch",
            "--no-pull",
            "--local-only",
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["errors"], serde_json::json!([]), "{doc}");
    assert_eq!(
        doc["local"]["worktrees"].as_array().unwrap().len(),
        1,
        "{doc}"
    );
    assert_eq!(doc["local"]["worktrees"][0]["branch"], "eligible", "{doc}");
    assert_eq!(doc["local"]["worktrees"][0]["status"], "removed", "{doc}");
    for (branch, path) in branches.iter().zip(paths) {
        assert_eq!(path.exists(), *branch != "eligible", "{branch}: {doc}");
        if *branch != "eligible" {
            assert_eq!(
                std::fs::read_to_string(path.join("README.md")).unwrap(),
                "# test"
            );
        }
    }
}

#[test]
fn dirty_orphan_worktrees_require_force_in_unattended_runs() {
    for json in [false, true] {
        for staged in [false, true] {
            let dir = init_repo();
            configure(&dir);
            let wt = add_merged_worktree(&dir, "orphan", "orphan-tree");
            let file = if staged { "README.md" } else { "untracked.txt" };
            std::fs::write(wt.join(file), "valuable uncommitted work").unwrap();
            if staged {
                assert!(
                    StdCommand::new("git")
                        .args(["add", file])
                        .current_dir(&wt)
                        .status()
                        .unwrap()
                        .success()
                );
            }
            assert!(
                StdCommand::new("git")
                    .args(["update-ref", "-d", "refs/heads/orphan"])
                    .current_dir(dir.path())
                    .status()
                    .unwrap()
                    .success()
            );
            for force in [false, true] {
                let mut cmd = Command::cargo_bin("git-wipe").unwrap();
                cmd.current_dir(dir.path()).args([
                    "--yes",
                    "--no-fetch",
                    "--no-pull",
                    "--local-only",
                ]);
                if json {
                    cmd.arg("--json");
                }
                if force {
                    cmd.arg("--force");
                }
                cmd.assert().success();
                assert_eq!(wt.exists(), !force);
                if !force {
                    assert_eq!(
                        std::fs::read_to_string(wt.join(file)).unwrap(),
                        "valuable uncommitted work"
                    );
                }
            }
        }
    }
}

#[test]
fn help_flag_shows_usage() {
    Command::cargo_bin("git-wipe")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Wipe out merged local branches"));
}

#[test]
fn version_flag_shows_version() {
    Command::cargo_bin("git-wipe")
        .unwrap()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("git-wipe"));
}

// ── Config subcommands ───────────────────────────────────────────────

#[test]
fn successful_config_mutations_emit_exactly_one_json_acknowledgement() {
    let dir = init_repo();
    for args in [
        vec!["set", "checkbusy", "false"],
        vec!["add", "protected", "release/*"],
        vec!["remove", "protected", "release/*"],
        vec!["add", "ignore", "wip/*"],
        vec!["remove", "ignore", "wip/*"],
        vec!["add", "remote", "origin"],
        vec!["remove", "remote", "origin"],
        vec!["add", "forgerepo", "origin"],
        vec!["remove", "forgerepo", "origin"],
        vec!["set", "branch.feature.wipe-protected", "true"],
        vec!["unset", "branch.feature.wipe-protected"],
        vec!["set", "branch.feature.wipe-ignored", "true"],
        vec!["unset", "branch.feature.wipe-ignored"],
    ] {
        let output = Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(dir.path())
            .arg("config")
            .args(&args)
            .arg("--json")
            .assert()
            .success()
            .get_output()
            .clone();
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["status"], "success");
        assert_eq!(value["action"], args[0]);
        let target = if args[1].starts_with("branch.") {
            args[1].to_string()
        } else {
            format!("wipe.{}", args[1])
        };
        assert_eq!(value["target"], target);
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn fatal_json_responses_preserve_the_command_schema_and_explicit_settings() {
    let dir = tempfile::tempdir().unwrap();
    let read = |args: &[&str]| {
        let output = Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(dir.path())
            .args(args)
            .assert()
            .failure()
            .get_output()
            .clone();
        assert!(output.stderr.is_empty());
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let status = read(&["status", "--json"]);
    assert_eq!(status["status"], "error");
    assert_eq!(status["entries"], serde_json::json!([]));
    assert!(status.get("local").is_none());
    let cleanup = read(&["--json", "--dry-run", "--effort", "3", "--jobs", "2"]);
    assert_eq!(cleanup["dry_run"], true);
    assert_eq!(cleanup["effort"], 3);
    assert_eq!(cleanup["jobs"], 2);
    assert!(cleanup["min_age"].is_null());
    let config = read(&["config", "set", "checkbusy", "false", "--json"]);
    assert_eq!(config["action"], "set");
    assert_eq!(config["target"], "wipe.checkbusy");
    assert!(config.get("local").is_none());
}

#[test]
fn fatal_cleanup_reports_keep_resolved_settings_and_do_not_invent_unresolved_ones() {
    let dir = init_repo();
    configure(&dir);
    for (key, value) in [
        ("wipe.effort", "3"),
        ("wipe.jobs", "2"),
        ("wipe.ignore", "["),
    ] {
        assert!(
            StdCommand::new("git")
                .args(["config", key, value])
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
    }
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["--json", "--dry-run", "--no-fetch", "--no-pull"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["effort"], 3);
    assert_eq!(response["jobs"], 2);
    assert_eq!(response["dry_run"], true);
    assert!(
        StdCommand::new("git")
            .args(["config", "wipe.effort", "invalid"])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["--json", "--dry-run"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(response["effort"].is_null());
    assert!(response["jobs"].is_null());
    assert_eq!(response["dry_run"], true);
}

#[test]
fn removing_local_config_does_not_copy_or_claim_to_remove_inherited_values() {
    let dir = init_repo();
    let global = dir.path().join("global-config");
    std::fs::write(&global, "[wipe]\nprotected = main\n").unwrap();
    assert!(
        StdCommand::new("git")
            .args(["config", "--local", "--add", "wipe.protected", "release/*"])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );
    let mut cmd = Command::cargo_bin("git-wipe").unwrap();
    cmd.current_dir(dir.path())
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["config", "remove", "protected", "release/*"])
        .assert()
        .success();
    let local = StdCommand::new("git")
        .args(["config", "--local", "--get-all", "wipe.protected"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(
        local.stdout.is_empty(),
        "inherited main must not become local"
    );
    let mut cmd = Command::cargo_bin("git-wipe").unwrap();
    cmd.current_dir(dir.path())
        .env("GIT_CONFIG_GLOBAL", &global)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["config", "remove", "protected", "main"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("inherited"));
}

#[test]
fn config_list_says_when_nothing_is_configured() {
    let dir = init_repo();
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("No configuration found"));
}

#[test]
fn config_list_shows_values() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("protected:"))
        .stderr(predicate::str::contains("main"))
        .stderr(predicate::str::contains("(all)"));
}

#[test]
fn config_summary_is_flush_left_headerless_and_uses_terminal_colors_only() {
    let dir = init_repo();
    configure(&dir);
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout("")
        .get_output()
        .clone();
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.starts_with("protected:"), "{text}");
    assert!(!text.contains("Current configuration"));
    assert!(!text.contains('\x1b'));
    assert!(
        text.lines()
            .all(|line| !line.starts_with(char::is_whitespace))
    );
    #[cfg(unix)]
    for (env, colored) in [(vec![], true), (vec![("NO_COLOR", "1")], false)] {
        let (success, output) = output_in_terminal(dir.path(), &["config", "list"], &env);
        assert!(success, "{output}");
        assert_eq!(output.contains('\x1b'), colored, "{output:?}");
    }
    #[cfg(unix)]
    {
        let (success, output) =
            output_in_terminal(dir.path(), &["config", "list", "--no-color"], &[]);
        assert!(success, "{output}");
        assert!(!output.contains('\x1b'), "{output:?}");
    }
}

#[test]
fn config_list_with_configured_remotes() {
    let dir = init_repo();
    let p = dir.path();

    // Set up a config with specific remotes
    StdCommand::new("git")
        .args(["config", "--add", "wipe.protected", "main"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "--add", "wipe.remote", "origin"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "--add", "wipe.remote", "upstream"])
        .current_dir(p)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("origin, upstream"));
}

#[test]
fn config_set_writes_the_value_to_git_config() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "remote", "upstream"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("Set wipe.remote = upstream"));

    // Verify with git config
    let output = StdCommand::new("git")
        .args(["config", "--get", "wipe.remote"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "upstream");
}

#[test]
fn config_set_replaces_every_value_of_a_multi_valued_key() {
    let dir = init_repo();

    // Two values: a plain `git config wipe.protected <v>` would fail here.
    for value in ["main", "develop"] {
        StdCommand::new("git")
            .args(["config", "--add", "wipe.protected", value])
            .current_dir(dir.path())
            .output()
            .unwrap();
    }

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "protected", "release"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("Set wipe.protected = release"));

    let output = StdCommand::new("git")
        .args(["config", "--get-all", "wipe.protected"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "release");
}

#[test]
fn config_add_and_remove_protected() {
    let dir = init_repo();
    let p = dir.path();

    // Add a protected pattern
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "protected", "release/*"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Added wipe.protected = release/*"));

    // Add another
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "protected", "main"])
        .current_dir(p)
        .assert()
        .success();

    // Verify both exist
    let output = StdCommand::new("git")
        .args(["config", "--get-all", "wipe.protected"])
        .current_dir(p)
        .output()
        .unwrap();
    let values = String::from_utf8_lossy(&output.stdout);
    assert!(values.contains("release/*"));
    assert!(values.contains("main"));

    // Remove one
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "remove", "protected", "release/*"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Removed wipe.protected = release/*",
        ));

    // Verify only main remains
    let output = StdCommand::new("git")
        .args(["config", "--get-all", "wipe.protected"])
        .current_dir(p)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "main");
}

#[test]
fn config_add_and_remove_remote() {
    let dir = init_repo();
    let p = dir.path();

    // Add remotes
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "remote", "origin"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Added wipe.remote = origin"));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "remote", "upstream"])
        .current_dir(p)
        .assert()
        .success();

    // Remove one
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "remove", "remote", "upstream"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Removed wipe.remote = upstream"));

    // Verify only origin remains
    let output = StdCommand::new("git")
        .args(["config", "--get-all", "wipe.remote"])
        .current_dir(p)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "origin");
}

// ── Clean workflow ───────────────────────────────────────────────────

#[test]
fn clean_dry_run_preserves_branches() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "-n", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("dry-run"))
        .stderr(predicate::str::contains("feature/done"));

    // Branches must still exist
    let branches = git_branches(&dir);
    assert!(branches.contains(&"feature/done".to_string()));
    assert!(branches.contains(&"feature/wip".to_string()));
}

#[test]
fn clean_deletes_merged_branch() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success();

    let branches = git_branches(&dir);
    assert!(!branches.contains(&"feature/done".to_string()));
    assert!(branches.contains(&"feature/wip".to_string()));
    assert!(branches.contains(&"main".to_string()));
}

#[test]
fn cleanup_says_when_no_branch_is_merged() {
    let dir = init_repo();
    configure(&dir);
    // No extra branches — nothing to delete

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("No merged local branches"));
}

#[test]
fn clean_remote_only_skips_local_deletion() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--remote-only"])
        .current_dir(dir.path())
        .assert()
        .success();

    // Local merged branch must NOT be deleted
    let branches = git_branches(&dir);
    assert!(branches.contains(&"feature/done".to_string()));
}

#[test]
fn clean_local_only_deletes_local() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--local-only"])
        .current_dir(dir.path())
        .assert()
        .success();

    let branches = git_branches(&dir);
    assert!(!branches.contains(&"feature/done".to_string()));
}

// ── Per-branch protection ───────────────────────────────────────────

#[test]
fn a_branch_can_be_protected_and_unprotected() {
    let dir = init_repo();
    let p = dir.path();

    // Protect a branch
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "branch.develop.wipe-protected", "true"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Set branch.develop.wipe-protected = true",
        ));

    // Verify with git config
    let output = StdCommand::new("git")
        .args(["config", "--get", "branch.develop.wipe-protected"])
        .current_dir(p)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "true");

    // Unprotect
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "unset", "branch.develop.wipe-protected"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Unset branch.develop.wipe-protected",
        ));

    // Verify key is removed
    let output = StdCommand::new("git")
        .args(["config", "--get", "branch.develop.wipe-protected"])
        .current_dir(p)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout).trim().is_empty(),
        "key should be unset after unprotect"
    );
}

#[test]
fn config_list_shows_branch_protected() {
    let dir = init_repo();
    let p = dir.path();
    configure(&dir);

    // Mark a branch as per-branch protected
    StdCommand::new("git")
        .args(["config", "branch.staging.wipe-protected", "true"])
        .current_dir(p)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("branch protected:"))
        .stderr(predicate::str::contains("staging"));
}

#[test]
fn clean_respects_branch_protected() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    // Mark the merged branch as per-branch protected
    let p = dir.path();
    StdCommand::new("git")
        .args(["config", "branch.feature/done.wipe-protected", "true"])
        .current_dir(p)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(p)
        .assert()
        .success();

    // feature/done should NOT be deleted because it is per-branch protected
    let branches = git_branches(&dir);
    assert!(
        branches.contains(&"feature/done".to_string()),
        "per-branch protected branch should not be deleted"
    );
    // main should still exist
    assert!(branches.contains(&"main".to_string()));
}

// ── Worktree config support ─────────────────────────────────────────

#[test]
fn config_set_from_linked_worktree_visible_in_main() {
    let (_dir, main_path, wt_path) = init_repo_with_worktree_config();

    // Run config commands from the linked worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "protected", "main"])
        .current_dir(&wt_path)
        .assert()
        .success();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "protected", "release/*"])
        .current_dir(&wt_path)
        .assert()
        .success();

    // Config should be visible from the main worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(&main_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("main"))
        .stderr(predicate::str::contains("release/*"));
}

#[test]
fn config_protect_from_linked_worktree_visible_in_main() {
    let (_dir, main_path, wt_path) = init_repo_with_worktree_config();

    // Seed minimal config so list doesn't show "no config"
    StdCommand::new("git")
        .args(["config", "--local", "--add", "wipe.protected", "main"])
        .current_dir(&main_path)
        .output()
        .unwrap();

    // Protect a branch from the linked worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "branch.develop.wipe-protected", "true"])
        .current_dir(&wt_path)
        .assert()
        .success();

    // Branch protection should be visible from the main worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(&main_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("develop"));
}

#[test]
fn clean_from_linked_worktree_with_worktree_config() {
    let (_dir, main_path, wt_path) = init_repo_with_worktree_config();

    // Configure from main worktree
    StdCommand::new("git")
        .args(["config", "--local", "--add", "wipe.protected", "main"])
        .current_dir(&main_path)
        .output()
        .unwrap();

    // Create and merge a branch from the main worktree
    StdCommand::new("git")
        .args(["checkout", "-b", "feature/done"])
        .current_dir(&main_path)
        .output()
        .unwrap();
    std::fs::write(main_path.join("done.txt"), "done").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&main_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "done"])
        .current_dir(&main_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(&main_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["merge", "feature/done"])
        .current_dir(&main_path)
        .output()
        .unwrap();

    // Run clean from the linked worktree — must succeed and see config
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--no-worktrees"])
        .current_dir(&wt_path)
        .assert()
        .success();

    // The merged branch should have been deleted
    let output = StdCommand::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .current_dir(&main_path)
        .output()
        .unwrap();
    let branches: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect();
    assert!(
        !branches.contains(&"feature/done".to_string()),
        "merged branch should be deleted when running from linked worktree"
    );
    assert!(branches.contains(&"main".to_string()));
}

// ── Locked worktree handling ────────────────────────────────────────

#[test]
fn clean_skips_locked_worktree() {
    let dir = init_repo();
    let p = dir.path();
    configure(&dir);

    // Create and merge a branch
    StdCommand::new("git")
        .args(["checkout", "-b", "feature/locked"])
        .current_dir(p)
        .output()
        .unwrap();
    std::fs::write(p.join("locked.txt"), "locked feature").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "locked feature"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["merge", "feature/locked"])
        .current_dir(p)
        .output()
        .unwrap();

    // Create a worktree for the merged branch and lock it
    let wt_path = p.join("wt-locked");
    StdCommand::new("git")
        .args([
            "worktree",
            "add",
            wt_path.to_str().unwrap(),
            "feature/locked",
        ])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["worktree", "lock", wt_path.to_str().unwrap()])
        .current_dir(p)
        .output()
        .unwrap();

    // Run clean — should skip the locked worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Skipping locked worktree"));

    // The locked worktree directory should still exist
    assert!(wt_path.exists(), "locked worktree should not be removed");

    // The branch cannot be deleted because it's still checked out in
    // the locked worktree — git refuses to delete it. This is expected:
    // the worktree removal was skipped, so branch deletion also fails
    // gracefully (logged as a warning).
    let branches = git_branches(&dir);
    assert!(
        branches.contains(&"feature/locked".to_string()),
        "branch should survive because its locked worktree prevents deletion"
    );
}

#[test]
fn clean_skips_locked_worktree_with_reason() {
    let dir = init_repo();
    let p = dir.path();
    configure(&dir);

    // Create and merge a branch
    StdCommand::new("git")
        .args(["checkout", "-b", "feature/locked-reason"])
        .current_dir(p)
        .output()
        .unwrap();
    std::fs::write(p.join("reason.txt"), "reason feature").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "reason feature"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["merge", "feature/locked-reason"])
        .current_dir(p)
        .output()
        .unwrap();

    // Create a worktree and lock it with a reason
    let wt_path = p.join("wt-locked-reason");
    StdCommand::new("git")
        .args([
            "worktree",
            "add",
            wt_path.to_str().unwrap(),
            "feature/locked-reason",
        ])
        .current_dir(p)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args([
            "worktree",
            "lock",
            wt_path.to_str().unwrap(),
            "--reason",
            "work in progress",
        ])
        .current_dir(p)
        .output()
        .unwrap();

    // Run clean — should show the lock reason
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Skipping locked worktree"))
        .stderr(predicate::str::contains("work in progress"));

    // Locked worktree must still exist
    assert!(wt_path.exists(), "locked worktree should not be removed");
}

#[test]
fn clean_recovers_from_a_stale_worktree_lock() {
    let dir = init_repo();
    let p = dir.path();
    configure(&dir);

    let wt_path = add_merged_worktree(&dir, "feature/stale-lock", "wt-stale-lock");
    StdCommand::new("git")
        .args([
            "worktree",
            "lock",
            "--reason",
            &format!("pid={}", common::DEAD_PID),
            wt_path.to_str().unwrap(),
        ])
        .current_dir(p)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Unlocked stale lock"));

    assert!(!wt_path.exists(), "a stale lock must not prevent removal");
    assert!(
        !git_branches(&dir).contains(&"feature/stale-lock".to_string()),
        "the branch should be deletable once its stale lock is cleared"
    );
}

#[test]
fn clean_dry_run_reports_stale_lock_intent_without_unlocking() {
    let dir = init_repo();
    let p = dir.path();
    configure(&dir);

    let wt_path = add_merged_worktree(&dir, "feature/stale-lock-dry", "wt-stale-lock-dry");
    StdCommand::new("git")
        .args([
            "worktree",
            "lock",
            "--reason",
            &format!("pid={}", common::DEAD_PID),
            wt_path.to_str().unwrap(),
        ])
        .current_dir(p)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--dry-run"])
        .current_dir(p)
        .assert()
        .success()
        .stderr(predicate::str::contains("Would unlock stale lock"));

    assert!(wt_path.exists(), "--dry-run must not remove the worktree");

    let output = StdCommand::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(p)
        .output()
        .unwrap();
    let listing = String::from_utf8_lossy(&output.stdout);
    assert!(
        listing.contains("locked"),
        "--dry-run must never actually unlock: {listing}"
    );
}

// ── Pull / fast-forward ─────────────────────────────────────────────

/// Fail at the fixture operation rather than letting a broken setup pass cleanup assertions.
fn remote_policy_git(path: &std::path::Path, args: &[&str]) -> String {
    let output = StdCommand::new("git")
        .args(args)
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn remote_policy_has_branch(path: &std::path::Path, branch: &str) -> bool {
    StdCommand::new("git")
        .args([
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ])
        .current_dir(path)
        .status()
        .unwrap()
        .success()
}

#[test]
fn disabled_remote_deletion_keeps_remote_branches_and_still_fetches_and_cleans_locally() {
    for dry_run in [true, false] {
        let (_dir, work, bare) = init_repo_with_remote();
        remote_policy_git(&work, &["branch", "feature/done"]);
        remote_policy_git(&work, &["push", "origin", "feature/done"]);
        remote_policy_git(&work, &["config", "wipe.noremote", "true"]);
        let mut command = Command::cargo_bin("git-wipe").unwrap();
        command.current_dir(&work).args(["--json", "--no-pull"]);
        if dry_run {
            command.arg("--dry-run");
        }
        let output = command.assert().success().get_output().stdout.clone();
        let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(report["remotes_skipped"], true);
        assert_eq!(report["remotes"], serde_json::json!([]));
        assert_eq!(report["fetch"]["skipped"], false);
        assert_eq!(report["fetch"]["remotes"][0]["name"], "origin");
        assert!(remote_policy_has_branch(&bare, "feature/done"));
        assert_eq!(remote_policy_has_branch(&work, "feature/done"), dry_run);
    }
}

#[test]
fn explicit_remote_overrides_replace_deletion_scope_without_changing_fetch_or_local_scope() {
    for remote_only in [false, true] {
        let (dir, work, origin) = init_repo_with_remote();
        remote_policy_git(&work, &["branch", "feature/done"]);
        remote_policy_git(&work, &["push", "origin", "feature/done"]);
        let mut other_remotes = Vec::new();
        for name in ["upstream", "other"] {
            let bare = dir.path().join(format!("{name}.git"));
            remote_policy_git(
                &work,
                &[
                    "clone",
                    "--bare",
                    origin.to_str().unwrap(),
                    bare.to_str().unwrap(),
                ],
            );
            remote_policy_git(&work, &["remote", "add", name, bare.to_str().unwrap()]);
            // Seed tracking refs once: the invocation's fetch must stay origin-only.
            remote_policy_git(&work, &["fetch", name]);
            other_remotes.push(bare);
        }
        remote_policy_git(&work, &["config", "wipe.remote", "origin"]);
        remote_policy_git(&work, &["config", "wipe.noremote", "true"]);
        let worktree = dir.path().join("linked");
        remote_policy_git(
            &work,
            &[
                "worktree",
                "add",
                "-b",
                "feature/worktree",
                worktree.to_str().unwrap(),
            ],
        );
        let mut command = Command::cargo_bin("git-wipe").unwrap();
        command.current_dir(&work).args([
            "--json",
            "--no-pull",
            "--remote",
            "upstream",
            "--remote",
            "other",
            "--remote",
            "upstream",
        ]);
        if remote_only {
            command.arg("--remote-only");
        }
        let output = command.assert().success().get_output().stdout.clone();
        let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(report["remotes_skipped"], false);
        assert_eq!(report["remotes"].as_array().unwrap().len(), 2);
        assert_eq!(report["remotes"][0]["remote"], "upstream");
        assert_eq!(report["remotes"][1]["remote"], "other");
        assert_eq!(report["fetch"]["remotes"].as_array().unwrap().len(), 1);
        assert_eq!(report["fetch"]["remotes"][0]["name"], "origin");
        assert!(remote_policy_has_branch(&origin, "feature/done"));
        for bare in &other_remotes {
            assert!(!remote_policy_has_branch(bare, "feature/done"));
        }
        assert_eq!(remote_policy_has_branch(&work, "feature/done"), remote_only);
        assert_eq!(worktree.exists(), remote_only);
    }
}

#[test]
fn invalid_remote_deletion_overrides_fail_before_fetching_or_deleting_local_branches() {
    let (_dir, work, bare) = init_repo_with_remote();
    remote_policy_git(&work, &["branch", "feature/done"]);
    remote_policy_git(&work, &["push", "origin", "feature/done"]);
    remote_policy_git(&work, &["config", "wipe.noremote", "true"]);
    // A fetch would recreate this ref, exposing validation that ran too late.
    remote_policy_git(
        &work,
        &["update-ref", "-d", "refs/remotes/origin/feature/done"],
    );
    for (args, expected) in [
        (
            vec!["--remote-only"],
            ["wipe.noremote disables", "wipe.noremote disables"],
        ),
        (
            vec!["--remote", "missing"],
            ["unknown remote `missing`", "unknown remote missing"],
        ),
    ] {
        for json in [false, true] {
            // JSON consumers get the plain text, without the backticks of the report.
            let expected = expected[usize::from(json)];
            let mut command = Command::cargo_bin("git-wipe").unwrap();
            command.current_dir(&work).args(["--yes"]).args(&args);
            if json {
                command.arg("--json");
                let output = command.assert().failure().get_output().stdout.clone();
                let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
                assert_eq!(report["status"], "error");
                assert!(String::from_utf8(output).unwrap().contains(expected));
            } else {
                command
                    .assert()
                    .failure()
                    .stderr(predicate::str::contains(expected));
            }
            assert!(remote_policy_has_branch(&work, "feature/done"));
            assert!(remote_policy_has_branch(&bare, "feature/done"));
            assert!(
                !remote_policy_git(&work, &["for-each-ref", "refs/remotes/origin"])
                    .contains("feature/done")
            );
        }
    }
}

#[test]
fn configuring_remotes_preserves_an_inherited_disable_until_explicitly_enabled() {
    for args in [
        vec!["config", "add", "remote", "origin"],
        vec!["config", "set", "ReMoTe", "origin"],
    ] {
        let dir = init_repo();
        // A cleanup needs a protected branch; the remote preference stays global.
        configure(&dir);
        let global = dir.path().join("global-config");
        // Existing mixed-case config files must retain the same inheritance behavior.
        let contents = "[wipe]\nnoRemote = true\n";
        std::fs::write(&global, contents).unwrap();
        let run = |args: &[&str]| {
            Command::cargo_bin("git-wipe")
                .unwrap()
                .current_dir(dir.path())
                .env("GIT_CONFIG_GLOBAL", &global)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args(args)
                .assert()
                .success()
                .get_output()
                .stdout
                .clone()
        };
        let report: serde_json::Value =
            serde_json::from_slice(&run(&["config", "list", "--json"])).unwrap();
        assert_eq!(report["configured"], true);
        assert_eq!(report["no_remote"], true);
        assert_eq!(report["protected"], serde_json::json!(["main"]));
        let preview: serde_json::Value =
            serde_json::from_slice(&run(&["--json", "--dry-run", "--no-fetch", "--no-pull"]))
                .unwrap();
        assert_eq!(preview["remotes_skipped"], true);
        run(&args);
        let report: serde_json::Value =
            serde_json::from_slice(&run(&["config", "list", "--json"])).unwrap();
        assert_eq!(report["no_remote"], true);
        run(&["config", "set", "noremote", "false"]);
        assert_eq!(
            remote_policy_git(dir.path(), &["config", "--local", "--get", "wipe.noremote"]),
            "false\n"
        );
        let report: serde_json::Value =
            serde_json::from_slice(&run(&["config", "list", "--json"])).unwrap();
        assert_eq!(report["no_remote"], false);
        assert_eq!(std::fs::read_to_string(global).unwrap(), contents);
    }
}

#[test]
fn remote_help_explains_that_deletions_happen_on_remote_repositories() {
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    // Help is wrapped, so a line break can fall anywhere in the sentence.
    let help = String::from_utf8(output.stdout).unwrap();
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        help.contains("Deletes branches on remote repositories"),
        "{help}"
    );
}

#[test]
fn valueless_global_no_remote_disables_deletion_and_an_empty_local_value_overrides_it() {
    let dir = init_repo();
    // A cleanup needs a protected branch; the remote preference stays global.
    configure(&dir);
    let global = dir.path().join("global-config");
    std::fs::write(&global, "[wipe]\nnoremote\n").unwrap();
    let run = |args: &[&str]| {
        Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(dir.path())
            .env("GIT_CONFIG_GLOBAL", &global)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone()
    };
    let report: serde_json::Value =
        serde_json::from_slice(&run(&["config", "list", "--json"])).unwrap();
    assert_eq!(report["no_remote"], true);
    let preview: serde_json::Value =
        serde_json::from_slice(&run(&["--json", "--dry-run", "--no-fetch", "--no-pull"])).unwrap();
    assert_eq!(preview["remotes_skipped"], true);
    remote_policy_git(dir.path(), &["config", "--local", "wipe.noremote", ""]);
    let report: serde_json::Value =
        serde_json::from_slice(&run(&["config", "list", "--json"])).unwrap();
    assert_eq!(report["no_remote"], false);
}

/// Create a local bare "remote", clone it, push an initial commit, and
/// configure git-wipe.  Returns (tempdir, work_path, bare_path).
fn init_repo_with_remote() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();

    // Bare remote
    let bare_path = dir.path().join("remote.git");
    StdCommand::new("git")
        .args([
            "init",
            "--bare",
            "--initial-branch=main",
            bare_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    // Clone → working repo
    let work_path = dir.path().join("work");
    StdCommand::new("git")
        .args([
            "clone",
            bare_path.to_str().unwrap(),
            work_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Initial commit + push
    std::fs::write(work_path.join("README.md"), "# test").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push", "-u", "origin", "main"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Configure git-wipe
    StdCommand::new("git")
        .args(["config", "--add", "wipe.protected", "main"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    (dir, work_path, bare_path)
}

/// Push a new commit to the bare remote from a temporary second clone.
fn advance_remote_branch(bare_path: &std::path::Path, parent_dir: &std::path::Path) {
    let pusher = parent_dir.join("pusher");
    StdCommand::new("git")
        .args([
            "clone",
            bare_path.to_str().unwrap(),
            pusher.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    std::fs::write(pusher.join("remote-new.txt"), "remote content").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "advance remote"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push"])
        .current_dir(&pusher)
        .output()
        .unwrap();
}

/// Return the SHA of a ref in a repo.
fn git_rev_parse(dir: &std::path::Path, refname: &str) -> String {
    let output = StdCommand::new("git")
        .args(["rev-parse", refname])
        .current_dir(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn no_pull_flag_accepted() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--no-pull"])
        .current_dir(dir.path())
        .assert()
        .success();
}

#[test]
fn effort_flag_accepted() {
    let dir = init_repo();
    configure(&dir);

    for level in ["1", "2", "3"] {
        Command::cargo_bin("git-wipe")
            .unwrap()
            .args(["-y", "--no-fetch", "--local-only", "--effort", level])
            .current_dir(dir.path())
            .assert()
            .success();
    }
}

#[test]
fn effort_flag_rejects_out_of_range_levels() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--effort", "4"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("4"));
}

#[test]
fn config_set_effort_roundtrips() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "effort", "3"])
        .current_dir(dir.path())
        .assert()
        .success();

    let output = StdCommand::new("git")
        .args(["config", "--get", "wipe.effort"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "3");

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("3 (thorough)"));
}

#[test]
fn jobs_flag_rejects_zero() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--jobs", "0"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("0 is not in 1.."));
}

#[test]
fn config_set_jobs_roundtrips() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "jobs", "4"])
        .current_dir(dir.path())
        .assert()
        .success();

    let output = StdCommand::new("git")
        .args(["config", "--get", "wipe.jobs"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "4");

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("jobs:"));
}

/// The acceptance criterion for #73: `--jobs` may only change the wall clock.
///
/// Both the JSON document (candidate ordering) and the human output (warning
/// ordering, prompts, summary) are compared verbatim; only the echoed job count
/// itself is allowed to differ.
#[test]
fn output_is_identical_whatever_the_job_count() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    // Enough branches that the work is actually spread over several workers.
    for n in 0..12 {
        let branch = format!("feature/extra-{n}");
        StdCommand::new("git")
            .args(["checkout", "-b", &branch, "main"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        std::fs::write(dir.path().join(format!("extra-{n}.txt")), "extra").unwrap();
        StdCommand::new("git")
            .args(["add", "."])
            .current_dir(dir.path())
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["commit", "-m", &format!("extra {n}")])
            .current_dir(dir.path())
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["checkout", "main"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        // Squash-merge half of them so the expensive strategies do real work.
        if n % 2 == 0 {
            StdCommand::new("git")
                .args(["merge", "--squash", &branch])
                .current_dir(dir.path())
                .output()
                .unwrap();
            StdCommand::new("git")
                .args(["commit", "-m", &format!("squash extra {n}")])
                .current_dir(dir.path())
                .output()
                .unwrap();
        }
    }

    let run = |jobs: &str, extra: &[&str]| {
        let mut args = vec![
            "-y",
            "--dry-run",
            "--no-fetch",
            "--local-only",
            "--effort",
            "3",
            "--jobs",
            jobs,
        ];
        args.extend_from_slice(extra);
        Command::cargo_bin("git-wipe")
            .unwrap()
            .args(&args)
            .current_dir(dir.path())
            .output()
            .unwrap()
    };

    // Human output: warnings, prompts and the summary, in order.
    assert_eq!(
        String::from_utf8_lossy(&run("1", &[]).stderr),
        String::from_utf8_lossy(&run("8", &[]).stderr),
        "--jobs must not change the human output"
    );

    // JSON document: candidate ordering above all.
    let mut serial: serde_json::Value =
        serde_json::from_slice(&run("1", &["--json"]).stdout).unwrap();
    let mut parallel: serde_json::Value =
        serde_json::from_slice(&run("8", &["--json"]).stdout).unwrap();

    // The effective job count is echoed in the document by design.
    serial.as_object_mut().unwrap().remove("jobs");
    parallel.as_object_mut().unwrap().remove("jobs");
    assert_eq!(serial, parallel);
}

/// The document echoes the job count actually used, so a run can be reproduced.
#[test]
fn json_reports_the_effective_job_count() {
    let dir = init_repo();
    configure(&dir);

    let doc = json_output(&dir, &["--json", "--dry-run", "--no-fetch", "--jobs", "3"]);
    assert_eq!(doc["jobs"], 3);
}

#[test]
fn min_age_flag_accepted() {
    let dir = init_repo();
    configure(&dir);

    for value in ["0", "30s", "15m", "2h", "7d", "1w"] {
        Command::cargo_bin("git-wipe")
            .unwrap()
            .args(["-y", "--no-fetch", "--local-only", "--min-age", value])
            .current_dir(dir.path())
            .assert()
            .success();
    }
}

#[test]
fn min_age_flag_rejects_garbage() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--min-age", "soon"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid duration"));
}

#[test]
fn min_age_keeps_a_freshly_created_worktree() {
    let dir = init_repo();
    configure(&dir);
    let wt_path = add_merged_worktree(&dir, "feature/fresh", "wt-fresh");

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--local-only", "--min-age", "1h"])
        .current_dir(dir.path())
        .assert()
        .success();

    assert!(
        wt_path.exists(),
        "a worktree created seconds ago must survive --min-age 1h"
    );
}

#[test]
fn min_size_flag_accepted() {
    let dir = init_repo();
    configure(&dir);

    for value in ["0", "512B", "100K", "100M", "2G"] {
        Command::cargo_bin("git-wipe")
            .unwrap()
            .args(["-y", "--no-fetch", "--local-only", "--min-size", value])
            .current_dir(dir.path())
            .assert()
            .success();
    }
}

#[test]
fn min_size_flag_rejects_garbage() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--min-size", "soon"])
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid size"));
}

#[test]
fn size_flag_accepted() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--local-only", "--size"])
        .current_dir(dir.path())
        .assert()
        .success();
}

#[test]
fn min_size_excludes_a_small_worktree() {
    let dir = init_repo();
    configure(&dir);
    let wt_path = add_merged_worktree(&dir, "feature/small", "wt-small");

    // The fixture worktree holds only a couple of small tracked files, so any
    // realistic --min-size excludes it.
    let doc = json_output(
        &dir,
        &["--json", "--no-fetch", "--local-only", "--min-size", "1G"],
    );

    let worktrees = doc["local"]["worktrees"].as_array().unwrap();
    let entry = worktrees
        .iter()
        .find(|w| w["branch"] == "feature/small")
        .expect("the small worktree should be reported");
    assert_eq!(entry["status"], "too_small");
    assert_eq!(doc["summary"]["worktrees_removed"], 0);
    assert!(wt_path.exists());
}

// ── Forced worktree removal ──────────────────────────────────────────

fn configure_lock_fixture(dir: &tempfile::TempDir) {
    configure(dir);
    // Developer-global ignore rules must not hide lock files from these fixtures.
    std::fs::write(dir.path().join(".git/info/exclude"), "!*\n").unwrap();
}

#[test]
fn yes_removes_lock_only_worktrees_with_git_and_with_a_configured_command() {
    for custom in [false, true] {
        // The configured command runs through `sh`, which is not assumed on other platforms.
        if custom && cfg!(not(unix)) {
            continue;
        }
        for state in ["untracked", "modified", "staged", "deleted"] {
            let dir = init_repo();
            configure_lock_fixture(&dir);
            for file in ["Cargo.lock", "mise.lock"] {
                std::fs::write(dir.path().join(file), "initial").unwrap();
            }
            for args in [vec!["add", "."], vec!["commit", "-m", "locks"]] {
                assert!(
                    StdCommand::new("git")
                        .args(args)
                        .current_dir(dir.path())
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
            }
            if custom {
                use_worktree_command(&dir);
            }
            let wt = add_merged_worktree(&dir, "feature/locks", "wt-locks");
            let file = if state == "untracked" {
                "uv.lock"
            } else {
                "mise.lock"
            };
            if state == "deleted" {
                std::fs::remove_file(wt.join(file)).unwrap();
            } else {
                std::fs::write(wt.join(file), "updated").unwrap();
            }
            if state == "staged" {
                assert!(
                    StdCommand::new("git")
                        .args(["add", file])
                        .current_dir(&wt)
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
            }
            let doc = json_output(&dir, &["--json", "--no-fetch", "--no-pull", "--local-only"]);
            assert!(!wt.exists(), "custom command: {custom}, {state}: {doc}");
            assert_eq!(doc["summary"]["worktrees_removed"], 1, "{doc}");
            assert!(!git_branches(&dir).contains(&"feature/locks".to_string()));
        }
    }
}

#[test]
fn fresh_ignored_churn_still_protects_an_old_worktree_with_min_age() {
    use std::time::{Duration, SystemTime};

    for file in ["mise.lock", ".qwen-session"] {
        let dir = init_repo();
        configure_lock_fixture(&dir);
        // An old commit and explicit file timestamps isolate churn from checkout freshness.
        assert!(
            StdCommand::new("git")
                .args([
                    "commit",
                    "--amend",
                    "--no-edit",
                    "--date=2000-01-01T00:00:00Z"
                ])
                .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        let wt = dir.path().join("wt-churn");
        assert!(
            StdCommand::new("git")
                .args(["worktree", "add", "-b", "feature/churn"])
                .arg(&wt)
                .arg("main")
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        let old = SystemTime::now() - Duration::from_secs(7 * 86_400);
        // Windows requires write access on handles used to set file timestamps.
        std::fs::OpenOptions::new()
            .write(true)
            .open(wt.join("README.md"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        std::fs::write(wt.join(file), "regenerable churn").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(wt.join(file))
            .unwrap()
            .set_modified(SystemTime::now())
            .unwrap();

        let args = [
            "--json",
            "--no-fetch",
            "--no-pull",
            "--local-only",
            "--min-age",
            "1d",
        ];
        let doc = json_output(&dir, &args);
        let entry = doc["local"]["worktrees"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["branch"] == "feature/churn")
            .unwrap();
        assert_eq!(entry["status"], "too_young", "{file}: {doc}");
        assert!(wt.exists());

        // Once the ignored churn is old too, the same age guard permits cleanup.
        std::fs::OpenOptions::new()
            .write(true)
            .open(wt.join(file))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let doc = json_output(&dir, &args);
        assert_eq!(doc["summary"]["worktrees_removed"], 1, "{file}: {doc}");
        assert!(!wt.exists());
    }
}

#[test]
fn strict_lock_policy_and_real_edits_preserve_worktrees() {
    for policy in ["cli", "config", "real edit"] {
        let dir = init_repo();
        configure_lock_fixture(&dir);
        let wt = add_merged_worktree(&dir, "feature/locks", "wt-locks");
        std::fs::write(wt.join("Cargo.lock"), "updated").unwrap();
        std::fs::write(wt.join("mise.lock"), "updated").unwrap();
        if policy == "real edit" {
            std::fs::write(wt.join("README.md"), "authored work").unwrap();
        }
        if policy == "config" {
            Command::cargo_bin("git-wipe")
                .unwrap()
                .current_dir(dir.path())
                .args(["config", "set", "ignorelocks", "false"])
                .assert()
                .success();
            assert_eq!(
                json_output(&dir, &["config", "list", "--json"])["ignore_locks"],
                false
            );
        }
        let mut args = vec!["--json", "--no-fetch", "--no-pull", "--local-only"];
        if policy == "cli" {
            args.push("--no-ignore-locks");
        }
        let doc = json_output(&dir, &args);
        assert!(wt.exists(), "{policy}: {doc}");
        assert_eq!(doc["summary"]["worktrees_removed"], 0);
        assert!(git_branches(&dir).contains(&"feature/locks".to_string()));
    }
}

#[test]
fn session_markers_remain_disposable_under_both_lock_opt_outs() {
    for opt_out in ["none", "cli", "config"] {
        let dir = init_repo();
        configure_lock_fixture(&dir);
        let wt = add_merged_worktree(&dir, "feature/session", "wt-session");
        std::fs::write(wt.join(".qwen-session"), "session pointer").unwrap();
        if opt_out == "config" {
            Command::cargo_bin("git-wipe")
                .unwrap()
                .current_dir(dir.path())
                .args(["config", "set", "ignorelocks", "false"])
                .assert()
                .success();
        }
        let mut args = vec!["--json", "--no-fetch", "--no-pull", "--local-only"];
        if opt_out == "cli" {
            args.push("--no-ignore-locks");
        }
        let doc = json_output(&dir, &args);
        assert!(!wt.exists(), "{opt_out}: {doc}");
    }
}

#[test]
fn orphan_lock_churn_is_disposable_but_real_staged_edits_survive() {
    for (real_edit, strict) in [(false, false), (false, true), (true, false)] {
        let dir = init_repo();
        configure_lock_fixture(&dir);
        let wt = add_merged_worktree(&dir, "orphan", "wt-orphan");
        std::fs::write(wt.join("mise.lock"), "updated").unwrap();
        let file = if real_edit { "README.md" } else { "Cargo.lock" };
        std::fs::write(wt.join(file), "staged content").unwrap();
        assert!(
            StdCommand::new("git")
                .args(["add", file])
                .current_dir(&wt)
                .output()
                .unwrap()
                .status
                .success()
        );
        // Restoring the working copy must not conceal a real staged edit from the baseline checks.
        if real_edit {
            std::fs::write(wt.join(file), "# test").unwrap();
        }
        assert!(
            StdCommand::new("git")
                .args(["update-ref", "-d", "refs/heads/orphan"])
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        let mut args = vec!["--json", "--no-fetch", "--no-pull", "--local-only"];
        if strict {
            args.push("--no-ignore-locks");
        }
        let doc = json_output(&dir, &args);
        assert_eq!(wt.exists(), real_edit || strict, "{doc}");
    }
}

#[test]
fn inventory_and_dry_run_share_lock_policy_without_mutating_files() {
    let dir = init_repo();
    configure_lock_fixture(&dir);
    let wt = add_merged_worktree(&dir, "feature/locks", "wt-locks");
    std::fs::write(wt.join("mise.lock"), "updated").unwrap();
    let before = repo_state(dir.path());
    let config = std::fs::read(dir.path().join(".git/config")).unwrap();
    let git_dir = StdCommand::new("git")
        .args(["rev-parse", "--absolute-git-dir"])
        .current_dir(&wt)
        .output()
        .unwrap();
    assert!(git_dir.status.success());
    let index_path =
        std::path::PathBuf::from(String::from_utf8(git_dir.stdout).unwrap().trim()).join("index");
    let index = std::fs::read(&index_path).unwrap();
    for jobs in ["1", "2"] {
        for strict in [false, true] {
            let mut args = vec!["status", "--json", "--jobs", jobs];
            if strict {
                args.push("--no-ignore-locks");
            }
            let doc = json_output(&dir, &args);
            let row = doc["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["branch"] == "feature/locks")
                .unwrap();
            assert_eq!(
                row["status"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!("dirty")),
                strict,
                "{doc}"
            );
        }
    }
    json_output(
        &dir,
        &[
            "--json",
            "--dry-run",
            "--no-fetch",
            "--no-pull",
            "--local-only",
        ],
    );
    assert_eq!(repo_state(dir.path()), before);
    assert_eq!(
        std::fs::read(dir.path().join(".git/config")).unwrap(),
        config
    );
    assert_eq!(std::fs::read(&index_path).unwrap(), index);
    assert_eq!(
        std::fs::read_to_string(wt.join("mise.lock")).unwrap(),
        "updated"
    );
}

/// Make `path` dirty with an untracked file.
fn dirty_worktree(path: &std::path::Path) {
    std::fs::write(path.join("untracked.log"), "noise").unwrap();
}

#[test]
fn yes_alone_keeps_a_dirty_worktree() {
    let dir = init_repo();
    configure(&dir);
    let wt_path = add_merged_worktree(&dir, "feature/dirty", "wt-dirty");
    dirty_worktree(&wt_path);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch", "--local-only"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("Skipping"));

    assert!(
        wt_path.exists(),
        "--yes without --force must not destroy uncommitted work"
    );
    assert!(git_branches(&dir).contains(&"feature/dirty".to_string()));
}

#[test]
fn yes_with_force_removes_a_dirty_worktree() {
    let dir = init_repo();
    configure(&dir);
    let wt_path = add_merged_worktree(&dir, "feature/dirty", "wt-dirty");
    dirty_worktree(&wt_path);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--force", "--no-fetch", "--local-only"])
        .current_dir(dir.path())
        .assert()
        .success();

    assert!(
        !wt_path.exists(),
        "--yes --force should force-remove the dirty worktree"
    );
    assert!(!git_branches(&dir).contains(&"feature/dirty".to_string()));
}

#[test]
fn config_set_minage_roundtrips() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "minage", "2h"])
        .current_dir(dir.path())
        .assert()
        .success();

    let output = StdCommand::new("git")
        .args(["config", "--get", "wipe.minage"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "2h");

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("min age"))
        .stderr(predicate::str::contains("2h"));
}

#[test]
fn config_set_minsize_roundtrips() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "minsize", "100M"])
        .current_dir(dir.path())
        .assert()
        .success();

    let output = StdCommand::new("git")
        .args(["config", "--get", "wipe.minsize"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "100M");

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("min size"))
        .stderr(predicate::str::contains("100M"));
}

#[test]
fn pull_fetches_only_eligible_upstreams_in_every_checkout_location() {
    for location in ["current", "linked", "unchecked"] {
        for no_fetch in [false, true] {
            for ignore in ["sibling", "upstream", "mapped-local-flag"] {
                let (dir, work, bare) = init_repo_with_remote();
                let git = |root: &std::path::Path, args: &[&str]| {
                    let out = StdCommand::new("git")
                        .args(args)
                        .current_dir(root)
                        .output()
                        .unwrap();
                    assert!(
                        out.status.success(),
                        "{args:?}: {}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                };
                git(&work, &["branch", "target"]);
                git(&work, &["config", "wipe.protected", "target"]);
                git(
                    &work,
                    &["branch", "--set-upstream-to=origin/main", "target"],
                );
                git(&bare, &["branch", "ignored-sibling", "main"]);
                git(&work, &["fetch", "origin"]);
                if ignore == "mapped-local-flag" {
                    git(&work, &["branch", "local-alias"]);
                    git(
                        &work,
                        &["branch", "--set-upstream-to=origin/main", "local-alias"],
                    );
                    git(
                        &work,
                        &["config", "branch.local-alias.wipe-ignored", "true"],
                    );
                } else {
                    let pattern = if ignore == "sibling" {
                        "ignored-*"
                    } else {
                        "main"
                    };
                    git(&work, &["config", "wipe.ignore", pattern]);
                }
                let linked = dir.path().join("linked");
                match location {
                    "current" => git(&work, &["checkout", "target"]),
                    "linked" => git(
                        &work,
                        &["worktree", "add", linked.to_str().unwrap(), "target"],
                    ),
                    _ => {}
                }
                let before = git_rev_parse(&work, "target");
                let sibling_before = git_rev_parse(&work, "origin/ignored-sibling");
                advance_remote_branch(&bare, dir.path());
                let advanced = git_rev_parse(&bare, "main");
                git(
                    &bare,
                    &["update-ref", "refs/heads/ignored-sibling", &advanced],
                );
                let mut command = Command::cargo_bin("git-wipe").unwrap();
                command
                    .current_dir(&work)
                    .args(["-y", "--json", "--remote-only"]);
                if no_fetch {
                    command.arg("--no-fetch");
                }
                let out = command.assert().success().get_output().clone();
                let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
                let expected = if ignore == "sibling" {
                    &advanced
                } else {
                    &before
                };
                assert_eq!(
                    &git_rev_parse(&work, "target"),
                    expected,
                    "{location} {no_fetch} {ignore}: {doc}"
                );
                if ignore == "sibling" {
                    assert_eq!(
                        git_rev_parse(&work, "origin/ignored-sibling"),
                        sibling_before
                    );
                    assert_eq!(doc["pull"]["branches"][0]["status"], "updated");
                } else {
                    assert_eq!(git_rev_parse(&work, "origin/main"), before);
                    assert!(doc["pull"]["branches"].as_array().unwrap().is_empty());
                }
            }
        }
    }
}

#[test]
fn pull_refuses_divergence_in_every_checkout_location() {
    for location in ["current", "linked", "unchecked"] {
        let (dir, work, bare) = init_repo_with_remote();
        let git = |args: &[&str]| {
            let out = StdCommand::new("git")
                .args(args)
                .current_dir(&work)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["checkout", "-b", "target"]);
        git(&["config", "wipe.protected", "target"]);
        git(&["branch", "--set-upstream-to=origin/main", "target"]);
        git(&["commit", "--allow-empty", "-m", "local divergence"]);
        let before = git_rev_parse(&work, "target");
        advance_remote_branch(&bare, dir.path());
        if location != "current" {
            git(&["checkout", "main"]);
        }
        let linked = dir.path().join("linked");
        if location == "linked" {
            git(&["worktree", "add", linked.to_str().unwrap(), "target"]);
        }
        let out = Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(&work)
            .args(["-y", "--json", "--no-fetch", "--remote-only"])
            .output()
            .unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(doc["pull"]["branches"][0]["status"], "failed", "{doc}");
        assert_eq!(git_rev_parse(&work, "target"), before);
        assert_eq!(
            doc["errors"][0]["message"], "target and origin/main have diverged",
            "{location}: {doc}"
        );
        let details = doc["errors"][0]["details"].to_string();
        assert!(
            details.contains("Rebase target onto origin/main or merge origin/main into it"),
            "{location}: {doc}"
        );
        assert_eq!(
            details.contains("Worktree: "),
            location != "unchecked",
            "{location}: {doc}"
        );
    }
}

#[test]
fn a_target_with_only_unpushed_commits_is_not_a_failed_pull() {
    for location in ["current", "linked", "unchecked"] {
        let (dir, work, _bare) = init_repo_with_remote();
        let git = |args: &[&str]| {
            let out = StdCommand::new("git")
                .args(args)
                .current_dir(&work)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        git(&["commit", "--allow-empty", "-m", "unpushed"]);
        let before = git_rev_parse(&work, "main");
        if location != "current" {
            git(&["checkout", "-b", "elsewhere"]);
        }
        if location == "linked" {
            let linked = dir.path().join("linked");
            git(&["worktree", "add", linked.to_str().unwrap(), "main"]);
        }
        let run = || {
            let out = Command::cargo_bin("git-wipe")
                .unwrap()
                .current_dir(&work)
                .args(["-y", "--json", "--no-fetch", "--remote-only"])
                .output()
                .unwrap();
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
        };

        let doc = run();
        assert_eq!(
            doc["pull"]["branches"][0]["status"], "updated",
            "{location}: {doc}"
        );
        assert_eq!(doc["errors"], serde_json::json!([]), "{location}: {doc}");
        assert_eq!(git_rev_parse(&work, "main"), before);

        // Having every known upstream commit must not hide a remote that did not answer.
        git(&["remote", "set-url", "origin", "/nonexistent/repository"]);
        let doc = run();
        assert_eq!(
            doc["pull"]["branches"][0]["status"], "failed",
            "{location}: {doc}"
        );
    }
}

#[test]
fn a_blocked_pull_names_the_blocking_file_and_its_worktree() {
    for location in ["current", "linked"] {
        for tracked in [true, false] {
            let (dir, work, bare) = init_repo_with_remote();
            let git = |args: &[&str]| {
                let out = StdCommand::new("git")
                    .args(args)
                    .current_dir(&work)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            };
            if tracked {
                // The remote changes this file too, so the local edit blocks the update.
                std::fs::write(work.join("remote-new.txt"), "original").unwrap();
                git(&["add", "remote-new.txt"]);
                git(&["commit", "-m", "track the file"]);
                git(&["push", "origin", "main"]);
            }
            let before = git_rev_parse(&work, "main");
            advance_remote_branch(&bare, dir.path());
            let checkout = if location == "linked" {
                let linked = dir.path().join("linked");
                git(&["checkout", "-b", "elsewhere"]);
                git(&["worktree", "add", linked.to_str().unwrap(), "main"]);
                linked
            } else {
                work.clone()
            };
            let blocking = checkout.join("remote-new.txt");
            std::fs::write(&blocking, "local work").unwrap();

            let run = |args: &[&str]| {
                Command::cargo_bin("git-wipe")
                    .unwrap()
                    .current_dir(&work)
                    // Git's wording is asserted below, so its language must be fixed.
                    .env("LC_ALL", "C")
                    .args(["-y", "--remote-only"])
                    .args(args)
                    .output()
                    .unwrap()
            };
            let cause = if tracked {
                "Your local changes to the following files would be overwritten"
            } else {
                "untracked working tree files would be overwritten"
            };

            let out = run(&[]);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.contains(cause), "{location} {tracked}: {stderr}");
            assert!(stderr.contains("\n    remote-new.txt\n"), "{stderr}");
            assert!(stderr.contains("\n  Worktree: "), "{stderr}");

            let out = run(&["--json"]);
            let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            let error = &doc["errors"][0];
            assert!(error["message"].as_str().unwrap().contains(cause), "{doc}");
            assert_eq!(error["details"][0], "  remote-new.txt", "{doc}");

            // Explaining the failure must not touch the user's work.
            assert_eq!(std::fs::read_to_string(&blocking).unwrap(), "local work");
            assert_eq!(git_rev_parse(&work, "main"), before);
        }
    }
}

#[test]
// APFS rejects invalid UTF-8 filenames; the stale-metadata case below covers its preflight.
#[cfg(all(unix, not(target_os = "macos")))]
fn non_utf8_worktree_paths_fail_before_fetch_unlock_or_any_deletion() {
    assert_non_utf8_worktree_preflight(false);
}

#[test]
#[cfg(unix)]
fn non_utf8_worktree_metadata_fails_before_fetch_unlock_or_any_deletion() {
    assert_non_utf8_worktree_preflight(true);
}

#[cfg(unix)]
fn assert_non_utf8_worktree_preflight(stale_metadata: bool) {
    use std::os::unix::ffi::OsStrExt;
    let (dir, work, bare) = init_repo_with_remote();
    let invalid = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"invalid-\xff"));
    let wt = if stale_metadata {
        dir.path().join("valid")
    } else {
        invalid.clone()
    };
    for (args, path) in [
        (vec!["worktree", "add", "-b", "feature/invalid"], Some(&wt)),
        (
            vec!["worktree", "lock", "--reason", "pid 4294967295"],
            Some(&wt),
        ),
        (vec!["branch", "also-merged"], None),
    ] {
        let mut cmd = StdCommand::new("git");
        cmd.args(args).current_dir(&work);
        if let Some(path) = path {
            cmd.arg(path);
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    if stale_metadata {
        // A stale inventory entry can contain arbitrary bytes even on APFS.
        // Keep a real locked checkout to verify that preflight preserves it too.
        let link = std::fs::read_to_string(wt.join(".git")).unwrap();
        let admin = std::path::Path::new(link.trim().strip_prefix("gitdir: ").unwrap());
        let mut record = invalid.join(".git").as_os_str().as_bytes().to_vec();
        record.push(b'\n');
        std::fs::write(admin.join("gitdir"), record).unwrap();
    }
    let before = git_rev_parse(&work, "origin/main");
    advance_remote_branch(&bare, dir.path());
    let out = Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(&work)
        .args(["-y", "--force", "--json"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let text = doc.to_string();
    assert!(
        text.contains("not valid UTF-8") && text.contains("git worktree move"),
        "{doc}"
    );
    assert_eq!(git_rev_parse(&work, "origin/main"), before);
    assert_eq!(git_rev_parse(&work, "also-merged"), before);
    assert_eq!(git_rev_parse(&work, "feature/invalid"), before);
    assert!(wt.exists());
    let inventory = StdCommand::new("git")
        .args(["worktree", "list", "--porcelain", "-z"])
        .current_dir(&work)
        .output()
        .unwrap();
    assert!(
        inventory
            .stdout
            .windows(b"locked pid 4294967295\0".len())
            .any(|part| part == b"locked pid 4294967295\0")
    );
}

#[test]
fn forced_git_colors_and_symbolic_aliases_do_not_change_quick_branch_discovery() {
    let (_dir, work, _bare) = init_repo_with_remote();
    let git = |args: &[&str]| {
        let out = StdCommand::new("git")
            .args(args)
            .current_dir(&work)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["branch", "merged"]);
    git(&["push", "origin", "merged"]);
    let scan = || {
        let out = Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(&work)
            .args([
                "-y",
                "--json",
                "--dry-run",
                "--no-fetch",
                "--no-pull",
                "--effort",
                "1",
            ])
            .assert()
            .success()
            .get_output()
            .clone();
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let before = scan();
    git(&["config", "color.ui", "always"]);
    git(&["config", "color.branch", "always"]);
    git(&[
        "symbolic-ref",
        "refs/heads/local-alias",
        "refs/heads/merged",
    ]);
    git(&[
        "symbolic-ref",
        "refs/remotes/origin/remote-alias",
        "refs/remotes/origin/merged",
    ]);
    let after = scan();
    assert_eq!(before["local"]["merged"], serde_json::json!(["merged"]));
    assert_eq!(after["local"]["merged"], before["local"]["merged"]);
    assert_eq!(after["remotes"], before["remotes"]);
    assert!(after["remotes"].to_string().contains("merged"));
}

#[test]
fn pull_updates_current_branch() {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    // Advance remote
    advance_remote_branch(&bare_path, dir.path());

    let before = git_rev_parse(&work_path, "HEAD");

    // Run git-wipe with pull enabled (default), fetch enabled
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y"])
        .current_dir(&work_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("Pulled"));

    let after = git_rev_parse(&work_path, "HEAD");
    assert_ne!(before, after, "main should have been fast-forwarded");
    assert!(
        work_path.join("remote-new.txt").exists(),
        "new file from remote should exist after pull"
    );
}

#[test]
fn no_pull_skips_fast_forward() {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    // Advance remote
    advance_remote_branch(&bare_path, dir.path());

    let before = git_rev_parse(&work_path, "HEAD");

    // Run git-wipe with --no-pull
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-pull"])
        .current_dir(&work_path)
        .assert()
        .success();

    let after = git_rev_parse(&work_path, "HEAD");
    assert_eq!(
        before, after,
        "main should NOT have been updated with --no-pull"
    );
}

#[test]
fn redirected_progress_emits_each_final_result_once_and_json_stays_quiet() {
    let (_dir, work_path, _bare_path) = init_repo_with_remote();
    for extra in [vec![], vec!["--verbose"], vec!["--json"]] {
        let output = Command::cargo_bin("git-wipe")
            .unwrap()
            .args(["-y", "--local-only", "--no-color"])
            .args(&extra)
            .current_dir(&work_path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if extra.contains(&"--json") {
            assert!(
                output.stderr.is_empty(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(document["fetch"]["remotes"][0]["status"], "updated");
            assert_eq!(document["pull"]["branches"][0]["status"], "updated");
        } else {
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(output.stdout.is_empty());
            assert!(!stderr.starts_with('\n'), "{stderr}");
            assert!(!stderr.contains("\n\n"), "{stderr}");
            assert!(!stderr.contains("Fetching"), "{stderr}");
            assert!(!stderr.contains("Pulling"), "{stderr}");
            for line in [
                "✔ Fetched and pruned 1 remote(s):",
                "  ✔ origin updated",
                "✔ Pulled 1 target branch(es):",
                "  ✔ main updated",
            ] {
                assert_eq!(
                    stderr.lines().filter(|actual| *actual == line).count(),
                    1,
                    "{stderr}"
                );
            }
            assert!(!stderr.contains("Remotes updated"), "{stderr}");
        }
    }
}

#[test]
fn pull_updates_branch_in_worktree() {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    // Create a second protected branch, push it, check out in a worktree
    StdCommand::new("git")
        .args(["checkout", "-b", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push", "-u", "origin", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Add develop as protected
    StdCommand::new("git")
        .args(["config", "--add", "wipe.protected", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Create a worktree for develop
    let wt_path = dir.path().join("wt-develop");
    StdCommand::new("git")
        .args(["worktree", "add", wt_path.to_str().unwrap(), "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Advance develop on the remote
    let pusher = dir.path().join("pusher-dev");
    StdCommand::new("git")
        .args([
            "clone",
            "-b",
            "develop",
            bare_path.to_str().unwrap(),
            pusher.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    std::fs::write(pusher.join("dev-new.txt"), "dev content").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "advance develop"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push"])
        .current_dir(&pusher)
        .output()
        .unwrap();

    let before = git_rev_parse(&work_path, "develop");

    // Run git-wipe — should pull develop via the worktree
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y"])
        .current_dir(&work_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("Pulled"));

    let after = git_rev_parse(&work_path, "develop");
    assert_ne!(
        before, after,
        "develop should have been fast-forwarded via worktree"
    );
    assert!(
        wt_path.join("dev-new.txt").exists(),
        "new file should be in the worktree after pull"
    );
}

#[test]
fn pull_updates_non_checked_out_branch_via_fetch() {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    // Create a second protected branch, push it, but do NOT check it out in a worktree
    StdCommand::new("git")
        .args(["checkout", "-b", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push", "-u", "origin", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Add develop as protected
    StdCommand::new("git")
        .args(["config", "--add", "wipe.protected", "develop"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Advance develop on the remote
    let pusher = dir.path().join("pusher-dev2");
    StdCommand::new("git")
        .args([
            "clone",
            "-b",
            "develop",
            bare_path.to_str().unwrap(),
            pusher.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    std::fs::write(pusher.join("dev-new2.txt"), "dev content 2").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "advance develop 2"])
        .current_dir(&pusher)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push"])
        .current_dir(&pusher)
        .output()
        .unwrap();

    let before = git_rev_parse(&work_path, "develop");

    // Run git-wipe — should update develop via fetch refspec
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y"])
        .current_dir(&work_path)
        .assert()
        .success();

    let after = git_rev_parse(&work_path, "develop");
    assert_ne!(
        before, after,
        "develop should have been fast-forwarded via fetch"
    );
}

#[test]
fn pull_dry_run_does_not_update() {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    // Advance remote
    advance_remote_branch(&bare_path, dir.path());

    let before = git_rev_parse(&work_path, "HEAD");

    // Run git-wipe with --dry-run
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "-n"])
        .current_dir(&work_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("dry-run"));

    let after = git_rev_parse(&work_path, "HEAD");
    assert_eq!(before, after, "HEAD should NOT change in dry-run mode");
}

// ── Not a git repository ────────────────────────────────────────────

#[test]
fn exits_with_error_when_not_in_a_git_repo() {
    let dir = tempfile::tempdir().unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("Not a git repository"));
}

#[test]
fn no_stack_trace_when_not_in_a_git_repo() {
    let dir = tempfile::tempdir().unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("Error:").not())
        .stderr(predicate::str::contains("stack backtrace").not());
}

// ── Deleted upstream detection ───────────────────────────────────────

/// Create a repo with a `feature/gone` branch whose remote branch was deleted,
/// plus a `feature/alive` branch still present on the remote. Neither branch is
/// merged into `main`, so only the deleted-upstream signal can find them.
fn init_repo_with_gone_upstream() -> (TempDir, std::path::PathBuf) {
    let (dir, work_path, bare_path) = init_repo_with_remote();

    for branch in ["feature/gone", "feature/alive"] {
        StdCommand::new("git")
            .args(["checkout", "-b", branch, "main"])
            .current_dir(&work_path)
            .output()
            .unwrap();
        std::fs::write(
            work_path.join(format!("{}.txt", branch.replace('/', "-"))),
            branch,
        )
        .unwrap();
        StdCommand::new("git")
            .args(["add", "."])
            .current_dir(&work_path)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["commit", "-m", branch])
            .current_dir(&work_path)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["push", "-u", "origin", branch])
            .current_dir(&work_path)
            .output()
            .unwrap();
    }
    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    // Delete the remote branch, as a merge-and-delete PR workflow would.
    StdCommand::new("git")
        .args(["branch", "-D", "feature/gone"])
        .current_dir(&bare_path)
        .output()
        .unwrap();

    (dir, work_path)
}

/// Local branch names in an arbitrary directory.
fn branches_in(path: &std::path::Path) -> Vec<String> {
    let output = StdCommand::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .current_dir(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect()
}

#[test]
fn gone_upstream_branch_is_reported_but_kept_by_default() {
    let (_dir, work_path) = init_repo_with_gone_upstream();

    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-pull", "--local-only", "--json"])
        .current_dir(&work_path)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    // Candidate reporting is structured; the redundant human heading is gone.
    let report: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let gone = report["local"]["branches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|branch| branch["branch"] == "feature/gone")
        .expect("the deleted-upstream branch is reported");
    assert_eq!(gone["reason"], "gone");
    assert_eq!(gone["selected"], false);

    let branches = branches_in(&work_path);
    assert!(
        branches.contains(&"feature/gone".to_string()),
        "must not be deleted without --delete-gone: {branches:?}"
    );
}

#[test]
fn delete_gone_removes_branch_with_deleted_upstream() {
    let (_dir, work_path) = init_repo_with_gone_upstream();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-pull", "--local-only", "--delete-gone"])
        .current_dir(&work_path)
        .assert()
        .success();

    let branches = branches_in(&work_path);
    assert!(!branches.contains(&"feature/gone".to_string()));
    assert!(
        branches.contains(&"feature/alive".to_string()),
        "branches with a live upstream must survive: {branches:?}"
    );
}

#[test]
fn gone_upstream_detection_requires_a_fetch() {
    let (_dir, work_path) = init_repo_with_gone_upstream();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args([
            "-y",
            "--no-fetch",
            "--no-pull",
            "--local-only",
            "--delete-gone",
        ])
        .current_dir(&work_path)
        .assert()
        .success()
        .stderr(predicate::str::contains("feature/gone").not());

    assert!(branches_in(&work_path).contains(&"feature/gone".to_string()));
}

#[test]
fn gone_upstream_detection_runs_in_dry_run_without_fetch() {
    let (_dir, work_path) = init_repo_with_gone_upstream();

    // Refresh remote-tracking refs out of band, as a user would before a preview.
    StdCommand::new("git")
        .args(["fetch", "--prune", "origin"])
        .current_dir(&work_path)
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args([
            "-y",
            "--dry-run",
            "--no-fetch",
            "--no-pull",
            "--local-only",
            "--delete-gone",
        ])
        .current_dir(&work_path)
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "(dry-run) Would delete local branch feature/gone",
        ));

    assert!(branches_in(&work_path).contains(&"feature/gone".to_string()));
}

// ── Ignored branches ─────────────────────────────────────────────────

#[test]
fn ignored_branch_is_not_offered_for_deletion() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    StdCommand::new("git")
        .args(["config", "--add", "wipe.ignore", "feature/*"])
        .current_dir(dir.path())
        .output()
        .unwrap();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["--dry-run", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("feature/done").not());

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success();

    let branches = git_branches(&dir);
    assert!(
        branches.contains(&"feature/done".to_string()),
        "an ignored branch must survive an auto-confirmed clean, got {branches:?}"
    );
}

#[test]
fn per_branch_ignore_flag_survives_clean() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "branch.feature/done.wipe-ignored", "true"])
        .current_dir(dir.path())
        .assert()
        .success();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success();

    assert!(git_branches(&dir).contains(&"feature/done".to_string()));
}

#[test]
fn config_add_ignore_and_list() {
    let dir = init_repo();
    configure(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "ignore", "wip/*"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("Added wipe.ignore = wip/*"));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("ignore:"))
        .stderr(predicate::str::contains("wip/*"));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "remove", "ignore", "wip/*"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("Removed wipe.ignore = wip/*"));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("wip/*").not());
}

#[test]
fn config_ignore_and_unignore_individual_branch() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "set", "branch.feature/done.wipe-ignored", "true"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Set branch.feature/done.wipe-ignored = true",
        ));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("branch ignored: feature/done"));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "unset", "branch.feature/done.wipe-ignored"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "Unset branch.feature/done.wipe-ignored",
        ));

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("branch ignored: (none)"));

    // Once unignored, the merged branch is a deletion candidate again.
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["-y", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success();
    assert!(!git_branches(&dir).contains(&"feature/done".to_string()));
}

#[test]
fn config_remove_ignore_keeps_the_other_patterns() {
    let dir = init_repo();
    configure(&dir);

    for pattern in ["wip/*", "scratch", "tmp/*"] {
        Command::cargo_bin("git-wipe")
            .unwrap()
            .args(["config", "add", "ignore", pattern])
            .current_dir(dir.path())
            .assert()
            .success();
    }

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "remove", "ignore", "scratch"])
        .current_dir(dir.path())
        .assert()
        .success();

    let output = StdCommand::new("git")
        .args(["config", "--get-all", "wipe.ignore"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    let patterns: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|l| l.to_string())
        .collect();
    assert_eq!(
        patterns,
        vec!["wip/*".to_string(), "tmp/*".to_string()],
        "remove ignore must preserve the remaining patterns and their order"
    );
}

#[test]
fn config_list_renders_empty_sections_as_none() {
    let dir = init_repo();

    // A config section that exists but holds no protected pattern.
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "add", "ignore", "wip/*"])
        .current_dir(dir.path())
        .assert()
        .success();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("protected: (none)"))
        .stderr(predicate::str::contains("ignore: wip/*"))
        .stderr(predicate::str::contains("branch ignored: (none)"));
}

// ── JSON output ──────────────────────────────────────────────────────

/// Run the binary and parse its stdout as the single JSON document it must be.
fn json_output(dir: &TempDir, args: &[&str]) -> serde_json::Value {
    json_output_at(dir.path(), args)
}

fn json_output_at(path: &std::path::Path, args: &[&str]) -> serde_json::Value {
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(args)
        .current_dir(path)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        stdout.lines().count(),
        1,
        "piped output must be a single compact JSON line, got: {stdout}"
    );
    serde_json::from_str(&stdout).expect("stdout must be valid JSON")
}

/// Remote detection runs the same strategies as local detection (#28): a
/// squash-merged remote branch is reported at the default effort, but not at
/// `--effort 1`.
#[test]
fn json_reports_squash_merged_remote_branches() {
    let (_dir, work, _bare) = init_repo_with_remote();

    StdCommand::new("git")
        .args(["checkout", "-b", "feature/squashed", "main"])
        .current_dir(&work)
        .output()
        .unwrap();
    std::fs::write(work.join("squashed.txt"), "squashed").unwrap();
    StdCommand::new("git")
        .args(["add", "."])
        .current_dir(&work)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "squashed feature"])
        .current_dir(&work)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push", "-u", "origin", "feature/squashed"])
        .current_dir(&work)
        .output()
        .unwrap();

    StdCommand::new("git")
        .args(["checkout", "main"])
        .current_dir(&work)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["merge", "--squash", "feature/squashed"])
        .current_dir(&work)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["commit", "-m", "squash merge"])
        .current_dir(&work)
        .output()
        .unwrap();
    StdCommand::new("git")
        .args(["push", "origin", "main"])
        .current_dir(&work)
        .output()
        .unwrap();

    let doc = json_output_at(&work, &["--json", "--dry-run", "--no-fetch"]);
    assert_eq!(doc["remotes"][0]["remote"], "origin");
    let merged = doc["remotes"][0]["merged"].as_array().unwrap();
    assert!(
        merged.iter().any(|b| b == "feature/squashed"),
        "default effort should report the squash-merged remote branch, got {merged:?}"
    );

    let quick = json_output_at(
        &work,
        &["--json", "--dry-run", "--no-fetch", "--effort", "1"],
    );
    let quick_merged = quick["remotes"][0]["merged"].as_array().unwrap();
    assert!(
        !quick_merged.iter().any(|b| b == "feature/squashed"),
        "quick effort keeps remote detection on ancestor merges, got {quick_merged:?}"
    );
}

#[test]
fn json_dry_run_reports_candidates_without_deleting() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    let doc = json_output(&dir, &["--json", "--dry-run", "--no-fetch"]);

    assert_eq!(doc["version"], 1);
    assert_eq!(doc["status"], "success");
    assert_eq!(doc["dry_run"], true);
    assert_eq!(doc["effort"], 2, "the default effort level is reported");
    assert_eq!(doc["local"]["merged"][0], "feature/done");
    assert_eq!(doc["local"]["branches"][0]["branch"], "feature/done");
    assert_eq!(doc["local"]["branches"][0]["reason"], "merged");
    assert_eq!(doc["local"]["branches"][0]["selected"], true);
    assert_eq!(doc["local"]["branches"][0]["status"], "dry_run");
    assert_eq!(doc["summary"]["local_branches_deleted"], 0);
    assert_eq!(doc["errors"].as_array().unwrap().len(), 0);

    // Nothing was touched.
    let branches = git_branches(&dir);
    assert!(branches.contains(&"feature/done".to_string()));
}

#[test]
fn json_run_reports_deleted_branches() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    let doc = json_output(&dir, &["--json", "--no-fetch"]);

    assert_eq!(doc["status"], "success");
    assert_eq!(doc["dry_run"], false);
    assert_eq!(doc["summary"]["local_branches_deleted"], 1);
    assert_eq!(doc["local"]["branches"][0]["branch"], "feature/done");
    assert_eq!(doc["local"]["branches"][0]["status"], "deleted");

    let branches = git_branches(&dir);
    assert!(!branches.contains(&"feature/done".to_string()));
    assert!(branches.contains(&"feature/wip".to_string()));
}

#[test]
fn json_implies_yes_without_prompting() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    // No `-y`: the run must still complete non-interactively.
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["--json", "--no-fetch"])
        .current_dir(dir.path())
        .assert()
        .success();

    assert!(!git_branches(&dir).contains(&"feature/done".to_string()));
}

#[test]
fn json_keeps_stdout_free_of_human_output() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["--json", "--dry-run", "--no-fetch"])
        .current_dir(dir.path())
        .output()
        .unwrap();

    assert!(
        output.stderr.is_empty(),
        "stderr must stay silent in JSON mode"
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with('{') && stdout.trim_end().ends_with('}'));
}

#[test]
fn json_reports_a_young_worktree_as_too_young() {
    let dir = init_repo();
    configure(&dir);
    let wt_path = add_merged_worktree(&dir, "feature/young", "wt-young");

    let doc = json_output(
        &dir,
        &["--json", "--no-fetch", "--local-only", "--min-age", "1h"],
    );

    assert_eq!(doc["min_age"], "1h");
    // Matched on the branch, not the path: macOS resolves the temp dir through
    // /private, so git reports a different string than the fixture holds.
    let worktrees = doc["local"]["worktrees"].as_array().unwrap();
    let entry = worktrees
        .iter()
        .find(|w| w["branch"] == "feature/young")
        .expect("the young worktree should be reported");
    assert_eq!(entry["status"], "too_young");
    assert_eq!(entry["kind"], "branch");
    assert_eq!(doc["summary"]["worktrees_removed"], 0);
    assert!(wt_path.exists());
}

#[test]
fn json_reports_fatal_error_outside_a_repository() {
    let dir = tempfile::tempdir().unwrap();

    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["--json", "--no-fetch"])
        .current_dir(dir.path())
        .env("GIT_CEILING_DIRECTORIES", dir.path())
        .output()
        .unwrap();

    assert!(!output.status.success(), "a fatal error must exit non-zero");
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["status"], "error");
    assert_eq!(doc["errors"][0]["kind"], "other");
    assert!(
        doc["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Not a git repository")
    );
}

#[test]
fn setup_json_refuses_to_prompt_and_reports_the_setup_action() {
    let dir = init_repo();
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["setup", "--json"])
        .current_dir(dir.path())
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["status"], "error");
    assert_eq!(doc["action"], "setup");
    assert_eq!(doc["target"], "wipe");
    assert!(!doc["errors"].as_array().unwrap().is_empty());
    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["config", "list", "--json"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("\"configured\":false"));
}

#[test]
fn json_requires_an_existing_configuration() {
    let dir = init_repo();
    // No `[wipe]` section: the wizard cannot run without a human.

    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["--json", "--no-fetch"])
        .current_dir(dir.path())
        .output()
        .unwrap();

    assert!(!output.status.success());
    let doc: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(doc["status"], "error");
    assert!(
        doc["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not configured")
    );
}

#[test]
fn config_list_json_reports_values() {
    let dir = init_repo();
    configure(&dir);

    let doc = json_output(&dir, &["config", "list", "--json"]);

    assert_eq!(doc["configured"], true);
    assert_eq!(doc["protected"][0], "main");
    assert_eq!(doc["ignore"].as_array().unwrap().len(), 0);
    assert!(
        doc["remotes"].is_null(),
        "no configured remote means all remotes"
    );
    for key in [
        "delete_worktree",
        "delete_branch",
        "before_delete_worktree",
        "after_delete_worktree",
        "before_delete_branch",
        "after_delete_branch",
    ] {
        assert!(doc[key].is_null(), "unset {key} means the built-in default");
    }
}

#[test]
fn config_list_json_reports_unconfigured_repository() {
    let dir = init_repo();

    let doc = json_output(&dir, &["config", "list", "--json"]);

    assert_eq!(doc["configured"], false);
    assert_eq!(doc["protected"].as_array().unwrap().len(), 0);
}

// ── Status subcommand ────────────────────────────────────────────────

/// Run `git wipe status` (or an alias) and return its stdout.
fn status_stdout(path: &std::path::Path, args: &[&str]) -> String {
    let output = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(args)
        .current_dir(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "status must exit 0");
    String::from_utf8(output.stdout).unwrap()
}

/// Snapshot of everything `status` promises not to touch.
fn repo_state(path: &std::path::Path) -> (String, String, String) {
    let read = |args: &[&str]| {
        let out = StdCommand::new("git")
            .args(args)
            .current_dir(path)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    (
        read(&["branch", "--format=%(refname:short)"]),
        read(&["worktree", "list", "--porcelain"]),
        read(&["for-each-ref", "--format=%(refname) %(objectname)"]),
    )
}

#[test]
fn status_lists_branches_and_worktrees() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);
    add_merged_worktree(&dir, "feature/wt", "wt");

    let out = status_stdout(dir.path(), &["status", "--no-color"]);

    assert!(
        out.lines()
            .next()
            .unwrap()
            .trim_start()
            .starts_with("BRANCH"),
        "first line must be the header, got: {out}"
    );
    for expected in [
        "STATUS",
        "BRANCH",
        "PATH",
        "main",
        "feature/done",
        "feature/wip",
        "feature/wt",
    ] {
        assert!(out.contains(expected), "{expected} missing from:\n{out}");
    }
}

#[test]
fn status_alias_list_behaves_identically() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    // Whether a whitespace-separated token is exactly what `format_age`
    // renders: a bare `?`, or digits followed by one of its unit suffixes.
    // Nothing else in the table (branch names, paths, sizes, statuses)
    // matches this shape — sizes use uppercase `B`/`K`/`M`/`G` and often a
    // `.`, so there is no ambiguity.
    fn is_age_token(token: &str) -> bool {
        token == "?"
            || (token.len() > 1
                && token.as_bytes()[..token.len() - 1]
                    .iter()
                    .all(u8::is_ascii_digit)
                && matches!(
                    token.as_bytes()[token.len() - 1],
                    b's' | b'm' | b'h' | b'd' | b'w'
                ))
    }

    // Ages tick between the two runs, so mask out the AGE column by its
    // value shape rather than its position — the point is that the alias
    // resolves to the same command, not that ages are frozen in time.
    let without_age = |args: &[&str]| {
        let mut lines = status_stdout(dir.path(), args)
            .lines()
            .map(|line| {
                line.split_whitespace()
                    .filter(|token| !is_age_token(token))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>();
        // Independently sampled ages can also change row order between runs.
        // Keep the header in place and duplicates intact; sort_rows tests
        // cover ordering separately from alias equivalence.
        if let Some(rows) = lines.get_mut(1..) {
            rows.sort();
        }
        lines
    };
    assert_eq!(
        without_age(&["status", "--no-color"]),
        without_age(&["list", "--no-color"]),
    );
}

#[test]
fn status_works_without_configuration() {
    // No `configure(&dir)`: the setup wizard must not fire, and the command
    // must answer rather than ask. A prompt would block on a non-TTY stdin.
    let dir = init_repo();
    add_branches(&dir);

    let assertion = Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["status", "--no-color"])
        .current_dir(dir.path())
        .assert()
        .success();
    let out = String::from_utf8(assertion.get_output().stdout.clone()).unwrap();
    assert!(out.contains("feature/wip"), "got:\n{out}");
    assert!(
        !String::from_utf8_lossy(&assertion.get_output().stderr).contains("setup"),
        "the setup wizard must not be mentioned"
    );
}

#[test]
fn status_changes_nothing() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);
    add_merged_worktree(&dir, "feature/wt", "wt");

    let before = repo_state(dir.path());
    status_stdout(dir.path(), &["status"]);
    status_stdout(dir.path(), &["status", "--merged"]);
    assert_eq!(before, repo_state(dir.path()), "status must not mutate");
}

#[test]
fn status_does_not_fetch() {
    let (dir, work, bare) = init_repo_with_remote();
    advance_remote_branch(&bare, dir.path());

    let before = git_rev_parse(&work, "refs/remotes/origin/main");
    status_stdout(&work, &["status"]);
    assert_eq!(
        before,
        git_rev_parse(&work, "refs/remotes/origin/main"),
        "status must never fetch"
    );
}

#[test]
fn status_json_emits_entries_and_no_action_fields() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    let doc = json_output(&dir, &["status", "--json"]);

    assert_eq!(doc["version"], 1);
    assert_eq!(doc["status"], "success");
    let entries = doc["entries"].as_array().unwrap();
    assert!(!entries.is_empty());
    assert!(entries[0]["status"].is_array());
    for absent in ["summary", "dry_run", "fetch", "pull", "local", "remotes"] {
        assert!(
            doc.get(absent).is_none(),
            "{absent} is an action field and must be absent"
        );
    }

    let merged: Vec<&str> = entries
        .iter()
        .filter(|e| {
            e["status"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "merged")
        })
        .map(|e| e["branch"].as_str().unwrap())
        .collect();
    assert_eq!(merged, ["feature/done"]);
}

#[test]
fn status_json_warns_about_stale_gone_detection() {
    let (_dir, work) = init_repo_with_gone_upstream();
    // `status` never fetches, so it reports what a *previous* prune left on
    // disk — which is exactly the staleness the warning is about.
    StdCommand::new("git")
        .args(["fetch", "--prune"])
        .current_dir(&work)
        .output()
        .unwrap();

    let doc = json_output_at(&work, &["status", "--json"]);

    let warnings = doc["warnings"].as_array().unwrap();
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("not fetched")),
        "expected a staleness warning, got {warnings:?}"
    );
    assert!(
        doc["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["status"].as_array().unwrap().iter().any(|s| s == "gone")),
        "the gone branch must be reported"
    );
}

#[test]
fn status_min_age_filters_entries() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    // Everything in the fixture was created seconds ago.
    let doc = json_output(&dir, &["status", "--json", "--min-age", "1w"]);
    assert_eq!(doc["entries"].as_array().unwrap().len(), 0);

    let doc = json_output(&dir, &["status", "--json", "--min-age", "0"]);
    assert!(!doc["entries"].as_array().unwrap().is_empty());
}

#[test]
fn status_skips_sizing_by_default() {
    let dir = init_repo();
    configure(&dir);
    add_merged_worktree(&dir, "feature/unsized", "wt-unsized");

    let doc = json_output(&dir, &["status", "--json"]);
    assert!(
        doc["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["size_kb"].is_null()),
        "sizing must be skipped unless --min-size or --size is given: {doc}"
    );
}

#[test]
fn status_size_flag_computes_sizes_without_filtering() {
    let dir = init_repo();
    configure(&dir);
    add_merged_worktree(&dir, "feature/sized", "wt-sized");

    let doc = json_output(&dir, &["status", "--json", "--size"]);
    let entries = doc["entries"].as_array().unwrap();
    assert!(
        entries.iter().any(|e| e["kind"] == "worktree"
            && e["branch"] == "feature/sized"
            && !e["size_kb"].is_null()),
        "the worktree row should have a computed size: {doc}"
    );
}

#[test]
fn status_min_size_filters_entries() {
    let dir = init_repo();
    configure(&dir);
    add_merged_worktree(&dir, "feature/small-wt", "wt-small");

    // The fixture worktree is tiny, so a large threshold excludes it, while
    // an unknown-size branch row (none here, since every row has a worktree
    // or is a plain branch) is unaffected either way.
    let doc = json_output(&dir, &["status", "--json", "--min-size", "1G"]);
    assert!(
        !doc["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["branch"] == "feature/small-wt"),
        "the small worktree must be filtered out: {doc}"
    );

    let doc = json_output(&dir, &["status", "--json", "--min-size", "0"]);
    assert!(
        doc["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["branch"] == "feature/small-wt"),
        "zero --min-size must keep everything: {doc}"
    );
}

#[test]
fn status_merged_only_filters_entries() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    let out = status_stdout(dir.path(), &["status", "--merged", "--no-color"]);
    assert!(out.contains("feature/done"), "got:\n{out}");
    assert!(!out.contains("feature/wip"), "got:\n{out}");
}

#[test]
fn status_no_color_strips_ansi() {
    let dir = init_repo();
    configure(&dir);
    add_branches(&dir);

    assert!(
        !status_stdout(dir.path(), &["status", "--no-color"]).contains('\x1b'),
        "--no-color must emit no ANSI escape"
    );
}

#[test]
fn status_orders_oldest_first() {
    let dir = init_repo();
    configure(&dir);
    let p = dir.path();

    // Two branches whose tips are years apart, so ordering is unambiguous.
    for (branch, date) in [
        ("old/one", "2001-01-01T00:00:00"),
        ("new/one", "2020-01-01T00:00:00"),
    ] {
        StdCommand::new("git")
            .args(["checkout", "-b", branch])
            .current_dir(p)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["commit", "--allow-empty", "-m", branch])
            .env("GIT_COMMITTER_DATE", date)
            .env("GIT_AUTHOR_DATE", date)
            .current_dir(p)
            .output()
            .unwrap();
        StdCommand::new("git")
            .args(["checkout", "main"])
            .current_dir(p)
            .output()
            .unwrap();
    }

    let doc = json_output(&dir, &["status", "--json"]);
    let order: Vec<&str> = doc["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["branch"].as_str())
        .collect();
    let old = order.iter().position(|b| *b == "old/one").unwrap();
    let new = order.iter().position(|b| *b == "new/one").unwrap();
    assert!(old < new, "oldest first, got {order:?}");
}

#[test]
fn status_help_documents_its_flags() {
    let dir = init_repo();

    Command::cargo_bin("git-wipe")
        .unwrap()
        .args(["status", "--help"])
        .current_dir(dir.path())
        .assert()
        .success()
        .stdout(
            predicate::str::contains("--merged")
                .and(predicate::str::contains("--min-age"))
                .and(predicate::str::contains("--min-size"))
                .and(predicate::str::contains("--size"))
                .and(predicate::str::contains("--effort"))
                .and(predicate::str::contains("--no-color")),
        );
}

/// A `[wipe]` section without any protected branch has no merge target, so it
/// must not pass for a configured repository.
#[test]
fn preferences_without_protection_are_not_a_configuration() {
    let dir = init_repo();
    add_branches(&dir);
    assert!(
        std::process::Command::new("git")
            .args(["config", "wipe.noremote", "true"])
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success()
    );

    Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir.path())
        .arg("--json")
        .assert()
        .failure()
        .stdout(predicate::str::contains("not configured"));

    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir.path())
        .args(["status", "--merged", "--json"])
        .assert()
        .success();
    let stdout = String::from_utf8_lossy(&output.get_output().stdout).into_owned();
    assert!(stdout.contains("feature/done"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn a_failing_before_hook_shows_its_output_in_the_terminal() {
    let dir = common::init_repo();
    common::configure(&dir);
    common::add_branches(&dir);
    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["config", "set", "beforeDeleteBranch"])
        .arg("echo refused by policy >&2; exit 3")
        .assert()
        .success();
    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["--yes", "--local-only", "--no-fetch", "--no-pull"])
        .assert()
        .stderr(predicate::str::contains("exited with status 3"))
        .stderr(predicate::str::contains("refused by policy"));
}

#[test]
fn an_invalid_stored_glob_names_the_setting_to_fix() {
    for key in ["protected", "ignore"] {
        let dir = init_repo();
        configure(&dir);
        let status = StdCommand::new("git")
            .current_dir(dir.path())
            .args(["config", "--add", &format!("wipe.{key}"), "wip/["])
            .status()
            .unwrap();
        assert!(status.success());
        Command::cargo_bin("git-wipe")
            .unwrap()
            .current_dir(dir.path())
            .args(["--dry-run", "--yes", "--local-only", "--no-fetch"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(format!("invalid wipe.{key}")));
    }
}

#[test]
fn an_unknown_configured_remote_is_reported_when_nothing_is_fetched() {
    let dir = init_repo();
    configure(&dir);
    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["config", "set", "remote", "no-such-remote"])
        .assert()
        .success();
    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        .args(["--dry-run", "--yes", "--no-fetch"])
        .assert()
        .success()
        .stderr(predicate::str::contains("unknown remote: no-such-remote"));
}

#[test]
fn a_repository_git_refuses_to_trust_is_not_reported_as_missing() {
    let dir = init_repo();
    configure(&dir);
    let empty = TempDir::new().unwrap();
    Command::cargo_bin("git-wipe")
        .unwrap()
        .current_dir(dir.path())
        // Git's own test switch: act as if another user owned the repository.
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")
        .env("GIT_CONFIG_GLOBAL", empty.path().join("none"))
        .arg("status")
        .assert()
        .failure()
        .stderr(predicate::str::contains("safe.directory"))
        .stderr(predicate::str::contains("Not a git repository").not());
}
