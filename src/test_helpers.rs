//! Shared test helpers for creating temporary git repositories.
//!
//! These helpers are only compiled in test builds.

use std::path::Path;
use std::process::Command;

use anyhow::Result;
use tempfile::TempDir;

use crate::git::Git;

/// The device that reads as an empty file, so git sees no configuration there.
const EMPTY_CONFIG: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

/// Hide the developer's git configuration from every test in this crate.
///
/// Tests spawn `git` and `git-wipe` in hundreds of places, and `git-wipe` reads
/// its own settings (`wipe.noremote`, `wipe.forge`, `wipe.checkbusy`, ...) from
/// git configuration. A developer who has set any of them globally would
/// otherwise see unrelated tests fail, or pass only on their machine. Setting
/// the variables once here, before `main` and before any thread exists, is
/// inherited by every child process, so no spawn site can forget it.
/// `HOME` is left alone because some tests assert on its expansion.
#[ctor::ctor(unsafe)]
fn isolate_git_from_the_developer_configuration() {
    // SAFETY: runs before `main`, while the process is still single-threaded.
    unsafe {
        std::env::set_var("GIT_CONFIG_GLOBAL", EMPTY_CONFIG);
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    }
}

/// Run a git command in `cwd`, ignoring its output.
///
/// Fixture setup only: the exit status is deliberately not checked, because
/// several fixtures run commands that are allowed to be no-ops.
pub fn git_in(cwd: &Path, args: &[&str]) -> Result<()> {
    Command::new("git").args(args).current_dir(cwd).output()?;
    Ok(())
}

/// Initialize a minimal git repo with a single commit on `main`.
pub fn init_repo() -> Result<(TempDir, Git)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path();

    Command::new("git")
        .args(["init", "--initial-branch=main"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(path)
        .output()?;

    std::fs::write(path.join("README.md"), "# test")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(path)
        .output()?;

    let git = Git::with_workdir(false, path);
    Ok((dir, git))
}

/// Create a repo with a merged branch `feature/done` and an unmerged branch `feature/wip`.
pub fn init_repo_with_branches() -> Result<(TempDir, Git)> {
    let (dir, git) = init_repo()?;
    let path = dir.path();

    // Create and merge a feature branch
    Command::new("git")
        .args(["checkout", "-b", "feature/done"])
        .current_dir(path)
        .output()?;
    std::fs::write(path.join("done.txt"), "done")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "feature done"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["checkout", "main"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["merge", "feature/done"])
        .current_dir(path)
        .output()?;

    // Create an unmerged branch
    Command::new("git")
        .args(["checkout", "-b", "feature/wip"])
        .current_dir(path)
        .output()?;
    std::fs::write(path.join("wip.txt"), "wip")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "work in progress"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["checkout", "main"])
        .current_dir(path)
        .output()?;

    Ok((dir, git))
}

/// Create a repo with a branch and a linked worktree for it.
pub fn init_repo_with_worktree() -> Result<(TempDir, Git, String)> {
    let (dir, git) = init_repo()?;
    let path = dir.path();

    Command::new("git")
        .args(["branch", "feature/wt"])
        .current_dir(path)
        .output()?;

    let wt_path = dir.path().join("worktree-feature");
    Command::new("git")
        .args(["worktree", "add", wt_path.to_str().unwrap(), "feature/wt"])
        .current_dir(path)
        .output()?;

    Ok((dir, git, wt_path.to_string_lossy().to_string()))
}

/// Create a clone whose `feature/gone` branch tracks a deleted remote branch.
///
/// Layout of the returned working clone:
/// - `main` — protected target, tracks `origin/main`
/// - `feature/gone` — one unmerged commit, upstream deleted then pruned
/// - `feature/alive` — one unmerged commit, upstream still present
/// - `feature/done` — merged into `main`, no upstream
///
/// Returns the tempdir holding both repos and a [`Git`] rooted in the clone.
pub fn init_repo_with_gone_upstream() -> Result<(TempDir, Git)> {
    let dir = tempfile::tempdir()?;
    let origin = dir.path().join("origin.git");
    let work = dir.path().join("work");

    // Seed repository, then turn it into the remote.
    let (seed, _) = init_repo()?;
    git_in(
        seed.path(),
        &["clone", "--bare", ".", origin.to_str().unwrap()],
    )?;
    git_in(
        dir.path(),
        &["clone", origin.to_str().unwrap(), work.to_str().unwrap()],
    )?;
    git_in(&work, &["config", "user.email", "test@test.com"])?;
    git_in(&work, &["config", "user.name", "Test"])?;

    for branch in ["feature/gone", "feature/alive"] {
        git_in(&work, &["checkout", "-b", branch, "main"])?;
        let file = format!("{}.txt", branch.replace('/', "-"));
        std::fs::write(work.join(file), branch)?;
        git_in(&work, &["add", "."])?;
        git_in(&work, &["commit", "-m", branch])?;
        git_in(&work, &["push", "-u", "origin", branch])?;
    }

    // A branch merged the classic way, with no upstream at all.
    git_in(&work, &["checkout", "-b", "feature/done", "main"])?;
    std::fs::write(work.join("done.txt"), "done")?;
    git_in(&work, &["add", "."])?;
    git_in(&work, &["commit", "-m", "feature done"])?;
    git_in(&work, &["checkout", "main"])?;
    git_in(&work, &["merge", "--no-ff", "-m", "merge", "feature/done"])?;

    // Drop the remote branch and prune, leaving `feature/gone` orphaned.
    git_in(&origin, &["branch", "-D", "feature/gone"])?;
    git_in(&work, &["fetch", "--prune", "origin"])?;

    let git = Git::with_workdir(false, &work);
    // Keep `seed` alive for the lifetime of the clone's object store copy.
    drop(seed);
    Ok((dir, git))
}

/// Create a repo with a merged branch, a linked worktree for it, and lock the worktree.
pub fn init_repo_with_locked_worktree() -> Result<(TempDir, Git, String)> {
    let (dir, git) = init_repo()?;
    let path = dir.path();

    // Create and merge a feature branch
    Command::new("git")
        .args(["checkout", "-b", "feature/locked-wt"])
        .current_dir(path)
        .output()?;
    std::fs::write(path.join("locked.txt"), "locked feature")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "locked feature"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["checkout", "main"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["merge", "feature/locked-wt"])
        .current_dir(path)
        .output()?;

    // Create a worktree for the merged branch
    let wt_path = dir.path().join("worktree-locked");
    Command::new("git")
        .args([
            "worktree",
            "add",
            wt_path.to_str().unwrap(),
            "feature/locked-wt",
        ])
        .current_dir(path)
        .output()?;

    // Lock the worktree
    Command::new("git")
        .args(["worktree", "lock", wt_path.to_str().unwrap()])
        .current_dir(path)
        .output()?;

    Ok((dir, git, wt_path.to_string_lossy().to_string()))
}

/// A pid far beyond any real OS's pid_max (Linux tops out at 4194304 even at
/// its highest configurable ceiling; macOS/BSD/Windows are far lower), so it
/// is guaranteed dead without spawning and reaping a process.
pub const DEAD_PID: u32 = 4_000_000_000;

/// Same as [`init_repo_with_locked_worktree`], but the lock reason embeds a
/// pid ([`DEAD_PID`]) guaranteed not to exist, so the lock reads as stale
/// rather than opaque or held.
pub fn init_repo_with_stale_locked_worktree() -> Result<(TempDir, Git, String)> {
    let (dir, git) = init_repo()?;
    let path = dir.path();

    // Create and merge a feature branch
    Command::new("git")
        .args(["checkout", "-b", "feature/stale-locked-wt"])
        .current_dir(path)
        .output()?;
    std::fs::write(path.join("stale-locked.txt"), "stale locked feature")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "stale locked feature"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["checkout", "main"])
        .current_dir(path)
        .output()?;
    Command::new("git")
        .args(["merge", "feature/stale-locked-wt"])
        .current_dir(path)
        .output()?;

    // Create a worktree for the merged branch
    let wt_path = dir.path().join("worktree-stale-locked");
    Command::new("git")
        .args([
            "worktree",
            "add",
            wt_path.to_str().unwrap(),
            "feature/stale-locked-wt",
        ])
        .current_dir(path)
        .output()?;

    // Lock the worktree with a reason embedding a pid confirmed dead.
    Command::new("git")
        .args([
            "worktree",
            "lock",
            "--reason",
            &format!("pid={DEAD_PID}"),
            wt_path.to_str().unwrap(),
        ])
        .current_dir(path)
        .output()?;

    Ok((dir, git, wt_path.to_string_lossy().to_string()))
}

/// Helper: create a repo with `extensions.worktreeConfig = true` and
/// a linked worktree, returning (tempdir, main_path, worktree_path).
pub fn init_repo_with_worktree_config() -> Result<(TempDir, std::path::PathBuf, std::path::PathBuf)>
{
    let dir = tempfile::tempdir()?;
    let main_path = dir.path().join("main-repo");
    std::fs::create_dir_all(&main_path)?;

    Command::new("git")
        .args(["init", "--initial-branch=main"])
        .current_dir(&main_path)
        .output()?;
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&main_path)
        .output()?;
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&main_path)
        .output()?;

    std::fs::write(main_path.join("README.md"), "# test")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(&main_path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(&main_path)
        .output()?;

    // Enable extensions.worktreeConfig
    Command::new("git")
        .args(["config", "extensions.worktreeConfig", "true"])
        .current_dir(&main_path)
        .output()?;

    // Create a branch and a linked worktree
    Command::new("git")
        .args(["branch", "feature/wt"])
        .current_dir(&main_path)
        .output()?;
    let wt_path = dir.path().join("linked-wt");
    Command::new("git")
        .args(["worktree", "add", wt_path.to_str().unwrap(), "feature/wt"])
        .current_dir(&main_path)
        .output()?;

    Ok((dir, main_path, wt_path))
}

/// Helper: create a repo with a local bare "remote" and tracking set up.
/// Returns (tempdir, workdir_path, bare_remote_path).
pub fn init_repo_with_local_remote() -> Result<(TempDir, std::path::PathBuf, std::path::PathBuf)> {
    let dir = tempfile::tempdir()?;

    // Create a bare "remote" repo
    let bare_path = dir.path().join("remote.git");
    Command::new("git")
        .args([
            "init",
            "--bare",
            "--initial-branch=main",
            bare_path.to_str().unwrap(),
        ])
        .output()?;

    // Clone it to get a working repo with tracking
    let work_path = dir.path().join("work");
    Command::new("git")
        .args([
            "clone",
            bare_path.to_str().unwrap(),
            work_path.to_str().unwrap(),
        ])
        .output()?;
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&work_path)
        .output()?;
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&work_path)
        .output()?;

    // Create an initial commit and push
    std::fs::write(work_path.join("README.md"), "# test")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(&work_path)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(&work_path)
        .output()?;
    Command::new("git")
        .args(["push", "-u", "origin", "main"])
        .current_dir(&work_path)
        .output()?;

    Ok((dir, work_path, bare_path))
}

/// Advance the bare remote by pushing from a temporary second clone.
pub fn advance_remote(bare_path: &Path, dir: &Path) -> Result<()> {
    let pusher = dir.join("pusher");
    Command::new("git")
        .args([
            "clone",
            bare_path.to_str().unwrap(),
            pusher.to_str().unwrap(),
        ])
        .output()?;
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(&pusher)
        .output()?;
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(&pusher)
        .output()?;
    std::fs::write(pusher.join("new.txt"), "new content")?;
    Command::new("git")
        .args(["add", "."])
        .current_dir(&pusher)
        .output()?;
    Command::new("git")
        .args(["commit", "-m", "remote advance"])
        .current_dir(&pusher)
        .output()?;
    Command::new("git")
        .args(["push"])
        .current_dir(&pusher)
        .output()?;
    Ok(())
}
