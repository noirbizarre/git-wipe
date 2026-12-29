//! The cleanup workflows against repositories using SHA-256 object IDs (#151).
//!
//! The rest of the suite runs on Git's default object format, so these cover
//! the places where a 64-character ID reaches a parser, a validator or a
//! comparison. The format is requested explicitly, never through
//! `GIT_DEFAULT_HASH`, so a plain `cargo test` exercises it everywhere.

use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::TempDir;

// Imported for its constructor too: it hides the developer's git configuration.
mod common;
use common::configure;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = StdCommand::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    // A silently failed setup step would let "the branch survives" pass for nothing.
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn identify(dir: &Path) {
    git(dir, &["config", "user.email", "test@test.com"]);
    git(dir, &["config", "user.name", "Test"]);
}

fn commit(dir: &Path, file: &str, content: &str) {
    std::fs::write(dir.join(file), content).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-m", &format!("{file}: {content}")]);
}

/// Without this, a fixture falling back to SHA-1 would pass every test here.
fn assert_sha256(dir: &Path) {
    assert_eq!(git(dir, &["rev-parse", "--show-object-format"]), "sha256");
    assert_eq!(git(dir, &["rev-parse", "HEAD"]).len(), 64);
}

fn repo() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    git(
        p,
        &["init", "--object-format=sha256", "--initial-branch=main"],
    );
    identify(p);
    commit(p, "README.md", "# test");
    configure(&dir);
    assert_sha256(p);
    dir
}

/// Create `branch` with one commit, then return to `main`.
fn branch_with_commit(dir: &Path, branch: &str) {
    git(dir, &["checkout", "-b", branch, "main"]);
    commit(dir, &format!("{}.txt", branch.replace('/', "-")), branch);
    git(dir, &["checkout", "main"]);
}

fn merged_branch(dir: &Path, branch: &str) {
    branch_with_commit(dir, branch);
    git(dir, &["merge", "--no-ff", "--no-edit", branch]);
}

fn branches(dir: &Path) -> Vec<String> {
    git(dir, &["branch", "--format=%(refname:short)"])
        .lines()
        .map(str::to_string)
        .collect()
}

fn wipe_json(dir: &Path, args: &[&str]) -> Value {
    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir)
        .args(args)
        .args(["--json", "--no-check-busy"])
        .assert()
        .success()
        .get_output()
        .clone();
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| panic!("{error}: {output:?}"))
}

fn clean(dir: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--yes", "--local-only", "--no-fetch", "--no-pull"];
    args.extend(extra);
    let report = wipe_json(dir, &args);
    assert_eq!(report["errors"], json!([]), "{report}");
    report
}

#[test]
fn a_merged_branch_is_deleted_and_an_unmerged_one_is_kept_in_a_sha256_repository() {
    let dir = repo();
    let p = dir.path();
    merged_branch(p, "feature/done");
    branch_with_commit(p, "feature/wip");

    let report = clean(p, &[]);

    assert_eq!(report["summary"]["local_branches_deleted"], 1, "{report}");
    assert_eq!(branches(p), ["feature/wip", "main"]);
}

#[test]
fn rebased_and_squashed_branches_are_detected_in_a_sha256_repository() {
    let dir = repo();
    let p = dir.path();

    // Rebase merge: each commit lands separately, under a new ID.
    branch_with_commit(p, "feature/rebased");
    commit(p, "unrelated.txt", "main moved");
    git(p, &["cherry-pick", "feature/rebased"]);
    // Editing the same file defeats tree comparisons, leaving the patch-id.
    commit(p, "feature-rebased.txt", "edited after the merge");

    // Squash merge followed by unrelated work: the trees no longer match.
    branch_with_commit(p, "feature/squashed");
    git(p, &["merge", "--squash", "feature/squashed"]);
    git(p, &["commit", "-m", "squashed"]);
    commit(p, "later.txt", "later work");

    // Two commits squashed into one, then edited: only the combined patch-id,
    // an --effort 3 strategy, still relates them.
    git(p, &["checkout", "-b", "feature/edited"]);
    commit(p, "edited.txt", "first\n");
    commit(p, "edited.txt", "first\nsecond\n");
    git(p, &["checkout", "main"]);
    git(p, &["merge", "--squash", "feature/edited"]);
    git(p, &["commit", "-m", "edited"]);
    commit(p, "edited.txt", "rewritten on main\n");

    branch_with_commit(p, "feature/wip");

    let preview = clean(p, &["--effort", "2", "--dry-run"]);
    assert_eq!(
        preview["local"]["merged"],
        json!(["feature/rebased", "feature/squashed"]),
        "{preview}"
    );

    let report = clean(p, &["--effort", "3"]);
    assert_eq!(report["summary"]["local_branches_deleted"], 3, "{report}");
    assert_eq!(branches(p), ["feature/wip", "main"]);
}

#[test]
fn linked_and_detached_worktrees_are_handled_in_a_sha256_repository() {
    let dir = repo();
    let p = dir.path();
    merged_branch(p, "feature/done");
    branch_with_commit(p, "feature/wip");
    // Kept outside the main worktree so they do not show up as untracked files.
    let linked = tempfile::tempdir().unwrap();
    let add = |name: &str, args: &[&str]| -> PathBuf {
        let path = linked.path().join(name);
        let mut command = vec!["worktree", "add", path.to_str().unwrap()];
        command.extend(args);
        git(p, &command);
        path
    };
    let done = add("done", &["feature/done"]);
    let wip = add("wip", &["feature/wip"]);
    // A detached HEAD is the one case where the inventory holds a raw 64-character ID.
    let detached = add("detached", &["--detach", "main"]);

    let status = wipe_json(p, &["status"]);
    let entries = status["entries"].as_array().unwrap();
    for branch in ["feature/done", "feature/wip"] {
        assert!(
            entries.iter().any(|entry| entry["branch"] == branch),
            "{status}"
        );
    }
    assert!(
        entries.iter().any(|entry| entry["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("detached"))),
        "{status}"
    );

    let report = clean(p, &[]);

    assert_eq!(report["summary"]["worktrees_removed"], 1, "{report}");
    assert!(!done.exists());
    assert!(wip.exists());
    assert!(detached.exists());
    assert_eq!(branches(p), ["feature/wip", "main"]);
}

#[test]
fn a_merged_branch_is_deleted_from_a_sha256_remote() {
    let dir = repo();
    let seed = dir.path();
    merged_branch(seed, "feature/done");
    branch_with_commit(seed, "feature/wip");

    let remote = tempfile::tempdir().unwrap();
    let origin = remote.path().join("origin.git");
    let work = remote.path().join("work");
    // A local clone inherits the object format of its source.
    git(seed, &["clone", "--bare", ".", origin.to_str().unwrap()]);
    git(
        seed,
        &["clone", origin.to_str().unwrap(), work.to_str().unwrap()],
    );
    identify(&work);
    git(&work, &["config", "--add", "wipe.protected", "main"]);
    assert_sha256(&work);

    let report = wipe_json(&work, &["--yes", "--remote-only", "--no-pull"]);

    assert_eq!(report["errors"], json!([]), "{report}");
    assert_eq!(report["summary"]["remote_branches_deleted"], 1, "{report}");
    assert_eq!(branches(&origin), ["feature/wip", "main"]);
}

/// The shell shim standing in for `git` needs a Unix system.
#[cfg(unix)]
#[test]
fn a_sha256_branch_whose_tip_changes_after_analysis_survives() {
    use std::os::unix::fs::PermissionsExt;

    let dir = repo();
    let p = dir.path();
    git(p, &["branch", "topic"]);
    commit(p, "later.txt", "later");
    let later = git(p, &["rev-parse", "HEAD"]);

    let path = std::env::var_os("PATH").unwrap();
    let real_git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    // Move the branch at the last moment: right before the conditional deletion.
    let bin = tempfile::tempdir().unwrap();
    let shim = bin.path().join("git");
    std::fs::write(
        &shim,
        r#"#!/bin/sh
set -eu
if [ "$1" = update-ref ]; then
    "$REAL_GIT" update-ref refs/heads/topic HEAD
fi
exec "$REAL_GIT" "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(p)
        .env(
            "PATH",
            std::env::join_paths(
                std::iter::once(bin.path().to_path_buf()).chain(std::env::split_paths(&path)),
            )
            .unwrap(),
        )
        .env("REAL_GIT", real_git)
        .args(["--yes", "--local-only", "--no-fetch", "--no-pull"])
        .args(["--json", "--no-check-busy"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {output:?}"));

    assert_eq!(
        report["local"]["branches"][0]["status"], "failed",
        "{report}"
    );
    assert_eq!(git(p, &["rev-parse", "topic"]), later);
}
