//! Deterministic subprocess races at the destructive backend boundary.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn executable(dir: &Path, name: &str, script: &str) {
    let path = dir.join(name);
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn real_git() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .unwrap()
}

/// The command a user would configure to remove worktrees with worktrunk.
const WORKTRUNK_RECIPE: &str = "wt remove \"${GIT_WIPE_BRANCH:-$GIT_WIPE_WORKTREE}\" --foreground --yes --no-delete-branch ${GIT_WIPE_FORCE:+--force}";

fn run(dir: &Path, bin: &Path, worktree_command: Option<&str>, mode: &str) -> serde_json::Value {
    if let Some(command) = worktree_command {
        git(dir, &["config", "wipe.deleteWorktree", command]);
    }
    let path = std::env::join_paths(
        std::iter::once(bin.to_path_buf())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(dir)
        .env("PATH", path)
        .env("REAL_GIT", real_git())
        .env("BACKEND_MODE", mode)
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
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| panic!("{error}: {output:?}"))
}

#[test]
fn a_worktree_command_leaves_the_branch_to_the_conditional_deletion_and_never_falls_back() {
    for mode in ["unchanged", "changed", "failed"] {
        let dir = common::init_repo();
        common::configure(&dir);
        let p = dir.path();
        git(p, &["branch", "topic"]);
        git(p, &["worktree", "add", "linked", "topic"]);
        git(
            p,
            &["config", "branch.topic.description", "authorized tip only"],
        );
        let bin = tempfile::tempdir().unwrap();
        executable(
            bin.path(),
            "wt",
            r#"#!/bin/sh
set -eu
case " $* " in *' --no-delete-branch '*) ;; *) exit 90;; esac
case " $* " in *' --force-delete '*) exit 91;; esac
if [ "$BACKEND_MODE" = failed ]; then exit 92; fi
if [ "$BACKEND_MODE" = changed ]; then
    "$REAL_GIT" -C linked commit --allow-empty -m 'concurrent backend work'
fi
"$REAL_GIT" worktree remove linked
"#,
        );
        let report = run(p, bin.path(), Some(WORKTRUNK_RECIPE), mode);
        if mode == "unchanged" {
            assert_eq!(git(p, &["branch", "--list", "topic"]), "");
            assert_eq!(report["summary"]["local_branches_deleted"], 1, "{report}");
            assert!(!p.join(".git/logs/refs/heads/topic").exists());
        } else {
            assert!(!git(p, &["branch", "--list", "topic"]).is_empty());
            assert_eq!(
                git(p, &["config", "branch.topic.description"]),
                "authorized tip only"
            );
            assert!(p.join(".git/logs/refs/heads/topic").exists());
            assert_ne!(
                report["local"]["branches"][0]["status"], "deleted",
                "{report}"
            );
            assert_eq!(p.join("linked").exists(), mode != "changed");
        }
    }
}

#[test]
fn a_checkout_created_after_selection_is_refused_and_releases_the_transaction_lock() {
    let dir = common::init_repo();
    common::configure(&dir);
    let p = dir.path();
    git(p, &["branch", "topic"]);
    git(p, &["config", "branch.topic.description", "keep"]);
    let reflog = p.join(".git/logs/refs/heads/topic");
    let before = std::fs::read(&reflog).unwrap();
    let bin = tempfile::tempdir().unwrap();
    executable(
        bin.path(),
        "git",
        r#"#!/bin/sh
set -eu
if [ "$1" = update-ref ]; then
    "$REAL_GIT" worktree add linked topic
fi
exec "$REAL_GIT" "$@"
"#,
    );
    let report = run(p, bin.path(), None, "checkout");
    assert_eq!(
        report["local"]["branches"][0]["status"], "failed",
        "{report}"
    );
    assert!(p.join("linked").exists());
    assert_eq!(git(p, &["config", "branch.topic.description"]), "keep");
    assert_eq!(std::fs::read(&reflog).unwrap(), before);
    // A subsequent normal ref update proves the aborted transaction released its lock.
    git(p, &["update-ref", "refs/heads/topic", "HEAD"]);
}

#[test]
fn a_tip_changed_during_git_worktree_removal_survives() {
    let dir = common::init_repo();
    common::configure(&dir);
    let p = dir.path();
    git(p, &["branch", "topic"]);
    git(p, &["worktree", "add", "linked", "topic"]);
    git(p, &["config", "branch.topic.description", "keep"]);
    let before = git(p, &["rev-parse", "topic"]);
    let bin = tempfile::tempdir().unwrap();
    executable(
        bin.path(),
        "git",
        r#"#!/bin/sh
set -eu
if [ "$1" = worktree ] && [ "$2" = remove ]; then
    "$REAL_GIT" -C "$3" commit --allow-empty -m 'concurrent backend work'
fi
exec "$REAL_GIT" "$@"
"#,
    );
    let report = run(p, bin.path(), None, "changed");
    assert_ne!(git(p, &["rev-parse", "topic"]), before);
    assert!(!p.join("linked").exists());
    assert_eq!(git(p, &["config", "branch.topic.description"]), "keep");
    assert!(p.join(".git/logs/refs/heads/topic").exists());
    assert_eq!(
        report["local"]["branches"][0]["status"], "failed",
        "{report}"
    );
}

#[test]
fn a_symbolic_replacement_at_the_cas_boundary_cannot_delete_its_target() {
    let dir = common::init_repo();
    common::configure(&dir);
    let p = dir.path();
    git(p, &["branch", "topic"]);
    let expected = git(p, &["rev-parse", "main"]);
    let bin = tempfile::tempdir().unwrap();
    executable(
        bin.path(),
        "git",
        r#"#!/bin/sh
set -eu
if [ "$1" = update-ref ]; then
    "$REAL_GIT" symbolic-ref refs/heads/topic refs/heads/main
fi
exec "$REAL_GIT" "$@"
"#,
    );
    let report = run(p, bin.path(), None, "symbolic");
    assert_eq!(git(p, &["rev-parse", "main"]), expected);
    assert_eq!(
        report["local"]["branches"][0]["status"], "failed",
        "{report}"
    );
    assert_eq!(
        git(p, &["symbolic-ref", "refs/heads/topic"]),
        "refs/heads/main"
    );
}

#[test]
fn a_ref_changed_after_the_last_check_is_protected_by_the_git_cas() {
    let dir = common::init_repo();
    common::configure(&dir);
    let p = dir.path();
    git(p, &["branch", "topic"]);
    git(p, &["config", "branch.topic.description", "keep"]);
    // A distinct immutable commit avoids relying on wall-clock commit timestamps.
    git(p, &["commit", "--allow-empty", "-m", "later"]);
    let later = git(p, &["rev-parse", "HEAD"]);
    let bin = tempfile::tempdir().unwrap();
    executable(
        bin.path(),
        "git",
        r#"#!/bin/sh
set -eu
if [ "$1" = update-ref ]; then
    "$REAL_GIT" update-ref refs/heads/topic HEAD
fi
exec "$REAL_GIT" "$@"
"#,
    );
    let report = run(p, bin.path(), None, "changed");
    assert_eq!(git(p, &["rev-parse", "topic"]), later);
    assert_eq!(git(p, &["config", "branch.topic.description"]), "keep");
    assert!(p.join(".git/logs/refs/heads/topic").exists());
    assert_eq!(
        report["local"]["branches"][0]["status"], "failed",
        "{report}"
    );
}

#[test]
fn a_remote_branch_updated_and_fetched_after_the_analysis_survives() {
    let dir = common::init_repo();
    common::configure(&dir);
    let p = dir.path();
    let outside = tempfile::tempdir().unwrap();
    let bare = outside.path().join("remote.git");
    let bare = bare.to_str().unwrap();
    git(p, &["init", "--bare", "--initial-branch=main", bare]);
    git(p, &["remote", "add", "origin", bare]);
    git(p, &["push", "origin", "main", "main:refs/heads/topic"]);
    git(p, &["fetch", "origin"]);
    let analyzed = git(p, &["rev-parse", "origin/topic"]);
    let bin = tempfile::tempdir().unwrap();
    // Another contributor pushes, and an editor fetches, just before the deletion:
    // the remote-tracking ref then agrees with the remote again.
    executable(
        bin.path(),
        "git",
        r#"#!/bin/sh
set -eu
if [ "$1" = push ]; then
    new=$("$REAL_GIT" commit-tree -p origin/topic -m 'concurrent work' 'origin/topic^{tree}')
    "$REAL_GIT" push --quiet origin "$new:refs/heads/topic"
    "$REAL_GIT" fetch --quiet origin
fi
exec "$REAL_GIT" "$@"
"#,
    );
    let path = std::env::join_paths(
        std::iter::once(bin.path().to_path_buf())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let output = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"))
        .current_dir(p)
        .env("PATH", path)
        .env("REAL_GIT", real_git())
        .args(["--yes", "--remote-only", "--remote", "origin"])
        .args(["--no-fetch", "--no-pull", "--json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|error| panic!("{error}: {output:?}"));
    let survivor = git(p, &["ls-remote", "origin", "refs/heads/topic"]);
    assert!(!survivor.is_empty(), "{report}");
    assert!(!survivor.starts_with(&analyzed), "{survivor}");
    assert_eq!(
        report["remotes"][0]["branches"][0]["status"], "failed",
        "{report}"
    );
}
