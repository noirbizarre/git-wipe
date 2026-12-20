//! Runs the commands users configure in place of git-wipe's own deletions.
//!
//! `wipe.deleteWorktree` and `wipe.deleteBranch` hold a shell command, and so do
//! the four `before…`/`after…` hook settings that run around a deletion. The
//! command receives what it needs through `GIT_WIPE_*` environment variables
//! rather than a template: no quoting or escaping rules to learn, and a path
//! that is not valid UTF-8 still arrives intact on Unix.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use crate::message::Message;

/// Path of the worktree being removed or whose branch is being deleted.
pub const WORKTREE_VAR: &str = "GIT_WIPE_WORKTREE";
/// Name of the branch, unset for a detached or orphan worktree.
pub const BRANCH_VAR: &str = "GIT_WIPE_BRANCH";
/// Commit the branch pointed at when git-wipe judged it safe to delete.
pub const TIP_VAR: &str = "GIT_WIPE_TIP";
/// Set to `1` when git-wipe has decided the removal must be forced.
pub const FORCE_VAR: &str = "GIT_WIPE_FORCE";

/// The `wipe.deleteWorktree` recipe that reproduces the deprecated
/// `wipe.worktrunk = true` behaviour.
///
/// `wt remove` accepts a branch or a path in the same argument, so the branch is
/// preferred and the path covers detached and orphan worktrees. `--no-delete-branch`
/// leaves the branch for git-wipe, which deletes it only if its tip is unchanged.
pub const WORKTRUNK_RECIPE: &str = "wt remove \"${GIT_WIPE_BRANCH:-$GIT_WIPE_WORKTREE}\" --foreground --yes --no-delete-branch ${GIT_WIPE_FORCE:+--force}";

/// What a configured command is told about its target.
#[derive(Debug, Default, Clone, Copy)]
pub struct Target<'a> {
    pub worktree: Option<&'a Path>,
    pub branch: Option<&'a str>,
    pub tip: Option<&'a str>,
    pub force: bool,
}

/// Run `command` through `sh -c`, from `dir`, with the target in its environment.
///
/// The command cannot prompt: its standard input is closed, so a command that
/// waits for an answer fails instead of hanging the whole run. Output is
/// captured and only shown if the command fails, which keeps the progress
/// display intact.
pub fn run(command: &str, dir: Option<&Path>, target: Target<'_>, verbose: bool) -> Result<()> {
    if verbose {
        eprintln!("  $ {command}");
    }
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(command);
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    // Variables inherited from an outer git-wipe run must not leak into a target
    // that does not have them, such as a branch for a detached worktree.
    for var in [WORKTREE_VAR, BRANCH_VAR, TIP_VAR, FORCE_VAR] {
        cmd.env_remove(var);
    }
    if let Some(worktree) = target.worktree {
        cmd.env(WORKTREE_VAR, worktree);
    }
    if let Some(branch) = target.branch {
        cmd.env(BRANCH_VAR, branch);
    }
    if let Some(tip) = target.tip {
        cmd.env(TIP_VAR, tip);
    }
    if target.force {
        cmd.env(FORCE_VAR, OsString::from("1"));
    }
    cmd.stdin(Stdio::null());

    let output = cmd
        .output()
        .with_context(|| format!("failed to start the configured command: {command}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut details = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if details.is_empty() {
        details = String::from_utf8_lossy(&output.stdout).trim().to_string();
    }
    let status = output.status.code().map_or_else(
        || "was stopped by a signal".to_string(),
        |c| format!("exited with status {c}"),
    );
    Err(Message::new("the configured command ")
        .value(command)
        .text(format!(" {status}"))
        .text(if details.is_empty() {
            String::new()
        } else {
            format!(": {details}")
        })
        .into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_command_receives_the_target_in_its_environment() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("out");
        let command = format!(
            "printf '%s|%s|%s|%s' \"$GIT_WIPE_WORKTREE\" \"$GIT_WIPE_BRANCH\" \"$GIT_WIPE_TIP\" \"$GIT_WIPE_FORCE\" > '{}'",
            out.display()
        );
        run(
            &command,
            None,
            Target {
                worktree: Some(Path::new("/tmp/a b")),
                branch: Some("feature/x"),
                tip: Some("abc123"),
                force: true,
            },
            false,
        )?;
        assert_eq!(std::fs::read_to_string(out)?, "/tmp/a b|feature/x|abc123|1");
        Ok(())
    }

    #[test]
    fn variables_without_a_value_are_unset_rather_than_inherited_or_empty() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = dir.path().join("out");
        let command = format!(
            "printf '%s' \"${{GIT_WIPE_BRANCH-unset}}${{GIT_WIPE_FORCE-unset}}\" > '{}'",
            out.display()
        );
        run(&command, None, Target::default(), false)?;
        assert_eq!(std::fs::read_to_string(out)?, "unsetunset");
        Ok(())
    }

    #[test]
    fn a_failing_command_reports_its_status_and_error_output() {
        let err = run("echo nope >&2; exit 3", None, Target::default(), false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("exited with status 3"), "{err}");
        assert!(err.contains("nope"), "{err}");
    }

    #[test]
    fn a_command_that_waits_for_input_fails_instead_of_hanging() {
        assert!(run("read answer", None, Target::default(), false).is_err());
    }

    #[test]
    fn the_command_runs_in_the_given_directory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        run("touch marker", Some(dir.path()), Target::default(), false)?;
        assert!(dir.path().join("marker").exists());
        Ok(())
    }
}
