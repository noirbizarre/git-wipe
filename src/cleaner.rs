//! The cleanup workflow: fetch, fast-forward, then delete what is merged.
//!
//! [`run`] drives the four phases described in the README and owns all the
//! interaction: it decides what to offer, collects selections and any required
//! confirmations, and reports what it did. Detection itself lives in [`crate::branches`] and
//! [`crate::worktrees`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::branches::{
    Effort, Filter, find_gone_local, find_merged_local, find_merged_remote, resolve_merge_targets,
};
use crate::config::Config;
use crate::duration::MinAge;
use crate::forge::{ForgeSetting, ForgeSource, RemoteForges};
use crate::git::{Git, GitCommandError, GitErrorKind, Worktree};
use crate::message::Message;
use crate::parallel;
use crate::pid;
use crate::report::{
    BranchReason, ItemStatus, LocalBranch, PulledBranch, RemoteBranch, RemoteFetch, RemoteReport,
    Report, StaleLock, StaleLockAction, WorktreeEntry, WorktreeKind, path_string,
};
use crate::size::{Size, format_bytes};
use crate::ui::{Ui, tilde_path};
use crate::user_command;
use crate::worktrees::{find_orphan_worktrees, is_too_young, worktree_size};

/// Report a failed operation to both the user and the JSON report.
fn fail(ui: &Ui, report: &mut Report, action: &str, target: &str, err: &anyhow::Error) {
    ui.report_failure(action, target, err);
    show_causes(ui, err);
    report.push_error(action, target, err);
}

/// Print what the headline of a failure leaves out, such as the output of a hook.
fn show_causes(ui: &Ui, err: &anyhow::Error) {
    let causes: Vec<Message> = crate::message::causes(err)
        .into_iter()
        .map(Message::from)
        .collect();
    ui.details(&causes);
}

/// [`fail`] for a failure on a filesystem path.
///
/// The user sees the `~`-shortened path; the JSON report keeps the absolute one
/// (see [`tilde_path`]), so consumers can match it against the paths they
/// already have.
fn fail_path(ui: &Ui, report: &mut Report, action: &str, path: &Path, err: &anyhow::Error) {
    ui.report_failure(action, &tilde_path(path), err);
    show_causes(ui, err);
    report.push_error(action, &path_string(path), err);
}

/// [`fail`] for a target branch that could not be updated, with what the user
/// needs to unblock it: the cause, the files involved and the worktree to fix.
fn fail_pull(
    git: &Git,
    ui: &Ui,
    report: &mut Report,
    branch: &str,
    upstream: &str,
    worktree: Option<&Path>,
    err: anyhow::Error,
) {
    let (kind, cause, mut details) = match err.downcast_ref::<GitCommandError>() {
        Some(gerr) => (
            gerr.kind,
            gerr.short_cause().to_string(),
            gerr.details().into_iter().map(Message::from).collect(),
        ),
        None => (GitErrorKind::Other, err.to_string(), Vec::new()),
    };
    // Commit history explains neither a network nor an authentication failure. A failed
    // probe must not replace the pull error either, so it counts as "not diverged".
    let diverged =
        kind == GitErrorKind::Other && git.has_diverged_from_upstream(branch).unwrap_or(false);
    let err = if diverged {
        details = vec![
            Message::new("Rebase ")
                .value(branch)
                .text(" onto ")
                .value(upstream)
                .text(" or merge ")
                .value(upstream)
                .text(" into it, then rerun git wipe."),
            // Divergence may coexist with another failure: never hide what git said.
            Message::new("Git reported: ").text(cause),
        ];
        Message::default()
            .value(branch)
            .text(" and ")
            .value(upstream)
            .text(" have diverged")
            .context(err)
    } else {
        err
    };

    let mut plain: Vec<String> = details.iter().map(ToString::to_string).collect();
    if let Some(path) = worktree {
        // The branch may be checked out away from the current directory.
        details.push(Message::new("Worktree: ").value(tilde_path(path)));
        plain.push(format!("Worktree: {}", path_string(path)));
    }
    ui.report_failure("pull", branch, &err);
    ui.details(&details);
    report.push_detailed_error("pull", branch, &err, plain);
}

/// Emit a warning to both the user and the JSON report.
fn warn(ui: &Ui, report: &mut Report, message: impl Into<Message>) {
    let message = message.into();
    ui.warning(&message.terminal());
    report.push_warning(message.to_string());
}

/// Commands run before and after git-wipe deletes a worktree or a local branch.
#[derive(Debug, Clone, Default)]
pub struct Hooks {
    pub before_delete_worktree: Option<String>,
    pub after_delete_worktree: Option<String>,
    pub before_delete_branch: Option<String>,
    pub after_delete_branch: Option<String>,
}

/// Options controlling cleaner behaviour, derived from CLI flags.
#[derive(Debug, Clone, Default)]
pub struct CleanerOptions {
    /// Negative polarity preserves default-on protection in direct callers.
    pub no_check_busy: bool,
    pub yes: bool,
    /// Force-remove dirty worktrees and explicitly bypass busy protection.
    pub force: bool,
    /// Negative polarity keeps derived defaults consistent with default-on filtering.
    pub no_ignore_locks: bool,
    pub dry_run: bool,
    pub no_fetch: bool,
    pub no_pull: bool,
    pub local_only: bool,
    pub remote_only: bool,
    /// Invocation-only deletion destinations; fetching keeps its configured scope.
    pub remotes: Vec<String>,
    pub no_worktrees: bool,
    pub delete_gone: bool,
    /// Shell command replacing `git worktree remove`; `None` uses Git.
    pub delete_worktree: Option<String>,
    /// A problem found while resolving the settings, reported with the run's own warnings.
    pub config_warning: Option<Message>,
    /// Shell command replacing the checked local branch deletion; `None` uses Git.
    pub delete_branch: Option<String>,
    /// Hooks run around each deletion; `None` runs nothing.
    pub hooks: Hooks,
    /// How thorough merge detection should be.
    pub effort: Effort,
    /// Whether the forge is asked about merged or closed pull/merge requests first.
    pub forge: ForgeSetting,
    /// Effective explicit destinations, independent of remotes being cleaned.
    pub forge_repos: Option<Vec<String>>,
    /// Minimum age a worktree must have before it may be removed.
    pub min_age: MinAge,
    /// Minimum on-disk size a worktree must have before it may be removed.
    pub min_size: Size,
    /// Compute and show worktree sizes, without filtering or excluding
    /// anything.
    pub show_size: bool,
    /// How many read-only git probes may run at once during analysis.
    ///
    /// Purely a wall-clock knob: 0 and 1 both mean "stay on this thread", and
    /// every value produces the same output. Mutating commands — fetch, pull,
    /// deletion, worktree removal — are never affected.
    pub jobs: usize,
}

/// Whether a local branch is pre-checked in the interactive prompt.
///
/// With a forge verdict (`forge_decided`), the forge is the authority: only
/// `pr-merged` and `pr-closed` branches are checked, and whatever git alone found (merged or
/// deleted upstream) is listed unchecked. Without one, git's findings are
/// trusted, a deleted upstream included (the usual footprint of a merged pull
/// request), except when the branch's worktree holds uncommitted changes.
fn default_selected(forge_decided: bool, is_pr: bool, dirty_worktree: bool) -> bool {
    if is_pr {
        true
    } else if forge_decided {
        false
    } else {
        !dirty_worktree
    }
}

/// Pre-checked state of each merged remote branch in the interactive prompt.
///
/// With a forge verdict only finished-request branches are checked; otherwise every
/// detected branch is.
fn remote_defaults(
    merged: &[String],
    pr_merged: &HashSet<String>,
    pr_closed: &HashSet<String>,
    forge_decided: bool,
) -> Vec<bool> {
    merged
        .iter()
        .map(|b| !forge_decided || pr_merged.contains(b) || pr_closed.contains(b))
        .collect()
}

/// The question put to the user for the local branches and worktrees.
///
/// `has_branches` is whether any branch is offered, `has_orphans` whether any
/// orphan worktree is.
fn local_prompt(has_branches: bool, has_orphans: bool) -> &'static str {
    if has_branches && has_orphans {
        "Select branches and worktrees to delete"
    } else if has_orphans {
        "Select orphan worktrees to remove"
    } else {
        "Select branches to delete"
    }
}

/// The candidate branches whose (actionable) worktree has uncommitted changes.
///
/// Probes run concurrently but are reduced in candidate order. A worktree
/// whose status cannot be read counts as dirty, because nothing proves that removing
/// it is safe. It also yields a warning, returned
/// alongside so the caller can surface it outside any spinner.
#[expect(
    clippy::too_many_arguments,
    reason = "shared guard inputs keep preliminary dirtiness probing consistent with removal"
)]
fn dirty_branches(
    git: &Git,
    candidates: &[String],
    wt_map: &HashMap<String, Worktree>,
    busy: &HashMap<PathBuf, crate::process::Process>,
    young: &HashSet<PathBuf>,
    small: &HashSet<PathBuf>,
    jobs: usize,
    ignore_locks: bool,
) -> (HashSet<String>, Vec<Message>) {
    let to_probe: Vec<(&String, &Worktree)> = candidates
        .iter()
        .filter_map(|branch| wt_map.get(branch).map(|wt| (branch, wt)))
        .filter(|(_, wt)| worktree_guard(wt, young, small, busy).is_none())
        .collect();
    let probes = parallel::map(&to_probe, jobs, |_, (_, wt)| {
        git.worktree_dirty(&wt.path, ignore_locks).map_err(|e| {
            Message::new("Could not check the status of ")
                .path(&wt.path)
                .text(format!(": {}", crate::message::summary(&e)))
        })
    });

    let mut dirty = HashSet::new();
    let mut warnings = Vec::new();
    for ((branch, _), probe) in to_probe.iter().zip(probes) {
        match probe {
            Ok(true) => {
                dirty.insert((*branch).clone());
            }
            Ok(false) => {}
            Err(message) => {
                dirty.insert((*branch).clone());
                warnings.push(message);
            }
        }
    }
    (dirty, warnings)
}

/// Run the full clean-up workflow.
///
/// Returns a structured [`Report`] of everything that was detected and done;
/// text mode discards it, `--json` serializes it to stdout.
pub fn run(git: &Git, config: &Config, ui: &Ui, opts: &CleanerOptions) -> Result<Report> {
    // Reject invalid deletion overrides before any fetch, pull or local mutation.
    let deletion_remotes = deletion_remotes(git, config, opts)?;
    // Fail before fetch/prune, pull, unlocking or deletion if paths cannot be represented safely.
    git.worktree_list()?;
    let mut report = Report::new(opts.dry_run, opts.effort, opts.min_age, opts.jobs.max(1));
    report.forge = opts.forge;
    if let Some(warning) = &opts.config_warning {
        warn(ui, &mut report, warning);
    }

    // The fetch reports an unknown remote by failing. Without it, a mistyped name would
    // only look like a remote that has nothing to delete.
    if opts.no_fetch
        && opts.remotes.is_empty()
        && let Some(remotes) = &deletion_remotes
    {
        let available = git.remotes()?;
        for remote in remotes.iter().filter(|r| !available.contains(r)) {
            warn(
                ui,
                &mut report,
                Message::new("wipe.remote names an unknown remote: ")
                    .yellow_value(remote)
                    .text(". Remove it with `git wipe config remove remote <NAME>`, or add the remote to Git."),
            );
        }
    }

    // Read protection and ignore rules once; every detection pass shares them.
    let filter = Filter::load(git, config)?;
    // A local ignore follows its configured upstream, even when the names differ.
    let ignored_branches = git.branch_ignored_list()?;
    let mut ignored_upstreams: HashMap<String, HashSet<String>> = HashMap::new();
    for branch in &ignored_branches {
        if let Some((remote, upstream)) = git.branch_upstream(branch)? {
            ignored_upstreams
                .entry(remote)
                .or_default()
                .insert(upstream);
        }
    }

    // PRs target protected branches' repositories, which may differ from the
    // fork being cleaned. Both scans share the selected repositories' answers.
    let forges = opts
        .forge
        .is_enabled()
        .then(|| {
            crate::forge::select_repositories(
                git,
                &filter,
                opts.forge,
                opts.forge_repos
                    .as_deref()
                    .or(config.forge_repos.as_deref()),
            )
        })
        .transpose()?
        .map(|remotes| RemoteForges::new(git, opts.forge, remotes));
    let forge: Option<&dyn ForgeSource> = forges.as_ref().map(|f| f as &dyn ForgeSource);

    // ── 1. Fetch & prune ─────────────────────────────────────────────

    // Freshness belongs to each upstream remote, not to the invocation: fetching
    // origin cannot authorize deletion based on an unrefreshed upstream ref.
    let mut refreshed_remotes = HashSet::new();

    report.fetch.skipped = opts.no_fetch;
    if !opts.no_fetch {
        // Per-branch ignores have the same invisibility contract as patterns.
        let mut fetch_ignores = config.ignore.clone();
        fetch_ignores.extend(ignored_branches);
        let remotes = effective_remotes(git, config)?;
        if !remotes.is_empty() {
            if opts.dry_run {
                ui.heading(&format!(
                    "Fetching and pruning {} remote(s):",
                    remotes.len()
                ));
                ui.bullet_list(&remotes);
                ui.dry_run("Skipping remote update.");
                for remote in &remotes {
                    report.fetch.remotes.push(RemoteFetch {
                        name: remote.clone(),
                        status: ItemStatus::DryRun,
                    });
                }
            } else {
                let mut failed: Vec<String> = Vec::new();
                let mut warnings = Vec::new();
                let mut errors = Vec::new();
                let mut progress = ui.progress_group(
                    &format!("Fetching and pruning {} remote(s):", remotes.len()),
                    &remotes,
                    !git.is_verbose(),
                );
                for (index, remote) in remotes.iter().enumerate() {
                    let mut remote_ignores = fetch_ignores.clone();
                    remote_ignores
                        .extend(ignored_upstreams.get(remote).into_iter().flatten().cloned());
                    let result = git.fetch_remote_prune(remote, &remote_ignores);
                    match result {
                        Ok(prune_warning) => {
                            if let Some(message) = prune_warning {
                                warnings.push(message);
                            }
                            refreshed_remotes.insert(remote.clone());
                            progress.item_finished(
                                index,
                                &format!("{} updated", console::style(remote).for_stderr().cyan()),
                                true,
                            );
                            report.fetch.remotes.push(RemoteFetch {
                                name: remote.clone(),
                                status: ItemStatus::Updated,
                            });
                        }
                        Err(e) => {
                            progress.item_finished(
                                index,
                                &format!("{} failed", console::style(remote).for_stderr().red()),
                                false,
                            );
                            errors.push((remote.clone(), e));
                            failed.push(remote.clone());
                            report.fetch.remotes.push(RemoteFetch {
                                name: remote.clone(),
                                status: ItemStatus::Failed,
                            });
                        }
                    }
                }
                let completed = if failed.is_empty() {
                    format!("Fetched and pruned {} remote(s):", remotes.len())
                } else {
                    format!(
                        "Fetch and prune finished for {} remote(s), {} failed:",
                        remotes.len(),
                        failed.len()
                    )
                };
                progress.finish(&completed);
                // Emit diagnostics after finalizing the live region so they cannot be overwritten.
                for message in warnings {
                    warn(ui, &mut report, &message);
                }
                for (remote, error) in errors {
                    fail(ui, &mut report, "fetch from", &remote, &error);
                }
                if !failed.is_empty() {
                    warn(
                        ui,
                        &mut report,
                        format!(
                            "Continuing without {} remote(s); detection results for {} may be stale.",
                            failed.len(),
                            failed.join(", ")
                        ),
                    );
                }
            }
        }
    }

    // ── 2. Pull / fast-forward target branches ─────────────────────

    report.pull.skipped = opts.no_pull;
    if !opts.no_pull {
        let targets = resolve_merge_targets(git, &filter)?;
        if !targets.is_empty() {
            let current = git.current_branch()?;
            let worktrees = git.worktree_list()?;

            // Map branch name → worktree path for branches checked out somewhere.
            let wt_map: HashMap<String, PathBuf> = worktrees
                .iter()
                .filter(|wt| !wt.is_bare)
                .filter_map(|wt| wt.branch.as_ref().map(|b| (b.clone(), wt.path.clone())))
                .collect();

            // Collect targets that have upstream tracking info.
            let mut pullable: Vec<(String, String, String)> = Vec::new(); // (branch, remote, upstream_branch)
            for target in &targets {
                if let Some((remote, upstream_branch)) = git.branch_upstream(target)? {
                    // Protection never overrides an ignore on the source being fetched.
                    if filter.is_ignored(&upstream_branch)
                        || ignored_upstreams
                            .get(&remote)
                            .is_some_and(|names| names.contains(&upstream_branch))
                    {
                        continue;
                    }
                    pullable.push((target.clone(), remote, upstream_branch));
                }
            }

            if pullable.is_empty() {
                ui.muted("No target branches with upstream tracking to pull.");
            } else {
                let display: Vec<String> = pullable
                    .iter()
                    .map(|(branch, remote, _)| format!("{branch} (from {remote})"))
                    .collect();
                if opts.dry_run {
                    ui.heading(&format!("Pulling {} target branch(es):", pullable.len()));
                    ui.bullet_list(&display);
                }
                let mut progress = (!opts.dry_run).then(|| {
                    ui.progress_group(
                        &format!("Pulling {} target branch(es):", pullable.len()),
                        &display,
                        !git.is_verbose(),
                    )
                });
                let mut errors = Vec::new();

                for (index, (branch, remote, upstream_branch)) in pullable.iter().enumerate() {
                    if opts.dry_run {
                        ui.dry_run(&format!(
                            "Would pull {} from {}.",
                            console::style(branch).for_stderr().cyan(),
                            console::style(format!("{remote}/{upstream_branch}"))
                                .for_stderr()
                                .cyan()
                        ));
                        report.pull.branches.push(PulledBranch {
                            branch: branch.clone(),
                            remote: remote.clone(),
                            upstream: upstream_branch.clone(),
                            status: ItemStatus::DryRun,
                        });
                        continue;
                    }

                    let result = if *branch == current {
                        // Checked out in the current working directory
                        git.pull_ff_only(remote, upstream_branch)
                    } else if let Some(wt_path) = wt_map.get(branch) {
                        // Checked out in another worktree
                        git.pull_ff_only_in(wt_path, remote, upstream_branch)
                    } else {
                        // Not checked out anywhere — fast-forward via fetch
                        git.fetch_update_branch(remote, upstream_branch, branch)
                    };

                    let status = match result {
                        Ok(()) => {
                            if let Some(progress) = &mut progress {
                                progress.item_finished(
                                    index,
                                    &format!(
                                        "{} updated",
                                        console::style(branch).for_stderr().cyan()
                                    ),
                                    true,
                                );
                            }
                            ItemStatus::Updated
                        }
                        Err(e) => {
                            if let Some(progress) = &mut progress {
                                progress.item_finished(
                                    index,
                                    &format!(
                                        "{} failed",
                                        console::style(branch).for_stderr().red()
                                    ),
                                    false,
                                );
                            }
                            errors.push((branch, format!("{remote}/{upstream_branch}"), e));
                            ItemStatus::Failed
                        }
                    };
                    report.pull.branches.push(PulledBranch {
                        branch: branch.clone(),
                        remote: remote.clone(),
                        upstream: upstream_branch.clone(),
                        status,
                    });
                }
                if let Some(progress) = progress {
                    let completed = if errors.is_empty() {
                        format!("Pulled {} target branch(es):", pullable.len())
                    } else {
                        format!(
                            "Pull finished for {} target branch(es), {} failed:",
                            pullable.len(),
                            errors.len()
                        )
                    };
                    progress.finish(&completed);
                }
                for (branch, upstream, error) in errors {
                    let worktree = wt_map.get(branch).map(PathBuf::as_path);
                    fail_pull(git, ui, &mut report, branch, &upstream, worktree, error);
                }
            }
        }
    }

    let mut total_deleted = 0usize;

    // ── 3. Local branches & worktrees ────────────────────────────────
    //
    // Merged local branches, their associated worktrees, and orphan
    // worktrees are presented in a single unified multiselect so the
    // user confirms everything in one pass.

    report.local.skipped = opts.remote_only;
    if !opts.remote_only {
        // Gone-upstream candidates need the same pre-analysis identity as merged ones.
        let gone_tips = git.ref_tips("refs/heads/")?;
        let merged = ui.spinner("Scanning local branches…", || {
            find_merged_local(git, &filter, opts.effort, opts.jobs, forge)
        })?;
        // Surfaced after the spinner: printing inside it would corrupt the
        // spinner's own line.
        for warning in &merged.warnings {
            warn(ui, &mut report, warning);
        }
        let mut expected_tips = merged.expected_tips;
        let pr_merged = merged.pr_merged;
        let pr_closed = merged.pr_closed;
        let forge_decided = merged.forge_answered;
        let merged = merged.candidates;

        // Branches whose upstream was deleted. Only meaningful with fresh
        // remote-tracking refs, so this requires a successful fetch — except in
        // --dry-run, where nothing is deleted and an empty preview would be
        // useless.
        let gone = {
            let found = ui.spinner("Scanning for deleted upstreams…", || {
                find_gone_local(git, &filter, &merged)
            })?;
            let mut gone = Vec::new();
            let mut stale = false;
            for branch in found {
                let fresh = git.branch_upstream(&branch)?.is_some_and(|(remote, _)| {
                    remote == "." || refreshed_remotes.contains(&remote)
                });
                if (fresh || opts.dry_run) && gone_tips.contains_key(&branch) {
                    stale |= !fresh;
                    expected_tips.insert(branch.clone(), gone_tips[&branch].clone());
                    gone.push(branch);
                }
            }
            if stale {
                warn(ui, &mut report, crate::status::STALE_GONE_WARNING);
            }
            gone
        };
        let gone_set: HashSet<String> = gone.iter().cloned().collect();

        report.local.merged = merged.clone();
        report.local.pr_merged = merged
            .iter()
            .filter(|b| pr_merged.contains(*b))
            .cloned()
            .collect();
        report.local.gone = gone.clone();
        report.local.pr_closed = merged
            .iter()
            .filter(|b| pr_closed.contains(*b))
            .cloned()
            .collect();

        // Everything the user may act on, in display order: content-merged
        // branches first, deleted-upstream ones after.
        let candidates: Vec<String> = merged.iter().chain(gone.iter()).cloned().collect();

        // Build a map of branch → worktree for branches that have one.
        let mut worktrees = git.worktree_list()?;
        // Explicit user force alone bypasses Busy; backend force is unrelated.
        let processes =
            crate::process::Snapshot::collect(!opts.no_check_busy && !opts.no_worktrees);
        let busy: HashMap<_, _> = if opts.force {
            HashMap::new()
        } else {
            worktrees
                .iter()
                .filter_map(|wt| {
                    processes
                        .busy(&wt.path)
                        .map(|process| (wt.path.clone(), process.clone()))
                })
                .collect()
        };

        // Inspect only cleanup candidates, without unlocking: selection and
        // every other guard must authorize a mutation before it happens.
        let mut orphans = if !opts.no_worktrees {
            find_orphan_worktrees(git, &filter)?
        } else {
            Vec::new()
        };
        let orphan_paths: HashSet<_> = orphans.iter().map(|wt| wt.path.clone()).collect();
        let mut pending_locks: HashMap<PathBuf, Worktree> = HashMap::new();
        let mut stale_locks: HashMap<PathBuf, StaleLock> = HashMap::new();
        for wt in &mut worktrees {
            let eligible = !opts.no_worktrees
                && (orphan_paths.contains(&wt.path)
                    || wt.branch.as_ref().is_some_and(|b| candidates.contains(b)));
            if eligible
                && wt.is_locked
                && wt
                    .lock_reason
                    .as_deref()
                    .and_then(pid::extract_pid)
                    .is_some_and(|pid| pid::pid_is_alive(pid) == Some(false))
            {
                pending_locks.insert(wt.path.clone(), wt.clone());
                wt.is_locked = false;
                wt.lock_reason = None;
            }
        }

        let wt_map: HashMap<String, Worktree> = worktrees
            .iter()
            .filter(|wt| !wt.is_bare)
            .filter_map(|wt| wt.branch.as_ref().map(|b| (b.clone(), (*wt).clone())))
            .collect();

        // Mirror inspection in the orphan snapshot; disk remains untouched.
        for wt in &mut orphans {
            if pending_locks.contains_key(&wt.path) {
                wt.is_locked = false;
                wt.lock_reason = None;
            }
        }

        // Worktrees created too recently to touch. Resolved once, up front:
        // each lookup costs a `git rev-parse` and the answer is consulted at
        // several points below. Those probes are read-only and independent, so
        // they overlap; the result is a set, and so order-insensitive anyway.
        let young: HashSet<PathBuf> = if opts.no_worktrees || opts.min_age.is_zero() {
            HashSet::new()
        } else {
            let to_age: Vec<&Worktree> = candidates
                .iter()
                .filter_map(|branch| wt_map.get(branch))
                .chain(orphans.iter())
                .filter(|wt| !busy.contains_key(&wt.path))
                .collect();
            parallel::map(&to_age, opts.jobs, |_, wt| {
                is_too_young(git, wt, opts.min_age)
            })
            .into_iter()
            .zip(&to_age)
            .filter(|(too_young, _)| *too_young)
            .map(|(_, wt)| wt.path.clone())
            .collect()
        };

        // Worktree sizes, in bytes. Resolved once, up front, the same way
        // `young` is: each measurement walks a directory tree, so it is
        // skipped entirely unless `--min-size` or `--size` asked for it.
        let need_size = !opts.no_worktrees && (opts.show_size || !opts.min_size.is_zero());
        let sizes: HashMap<PathBuf, u64> = if !need_size {
            HashMap::new()
        } else {
            let to_size: Vec<&Worktree> = candidates
                .iter()
                .filter_map(|branch| wt_map.get(branch))
                .chain(orphans.iter())
                .filter(|wt| !busy.contains_key(&wt.path))
                .collect();
            parallel::map(&to_size, opts.jobs, |_, wt| worktree_size(wt))
                .into_iter()
                .zip(&to_size)
                .filter_map(|(size, wt)| size.map(|s| (wt.path.clone(), s)))
                .collect()
        };

        // Worktrees smaller than `--min-size`. Empty (and therefore free to
        // check) when the guard is disabled.
        let small: HashSet<PathBuf> = if opts.min_size.is_zero() {
            HashSet::new()
        } else {
            sizes
                .iter()
                .filter(|&(_, &bytes)| bytes < opts.min_size.as_bytes())
                .map(|(path, _)| path.clone())
                .collect()
        };

        let (orphan_guarded, orphan_actionable): (Vec<_>, Vec<_>) = orphans
            .into_iter()
            .partition(|wt| worktree_guard(wt, &young, &small, &busy).is_some());

        // Report guarded worktrees (both branch-associated and orphan).
        if !opts.no_worktrees {
            for branch in &candidates {
                if let Some(wt) = wt_map.get(branch)
                    && let Some(guard) = worktree_guard(wt, &young, &small, &busy)
                {
                    ui.muted(&guard.skip_message(wt, opts.min_age, opts.min_size));
                    report.local.worktrees.push(WorktreeEntry {
                        path: path_string(&wt.path),
                        branch: wt.branch.clone(),
                        kind: WorktreeKind::Branch,
                        status: guard.status(),
                        size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                        stale_lock: stale_locks.get(&wt.path).cloned(),
                    });
                }
            }
            for wt in &orphan_guarded {
                let guard =
                    worktree_guard(wt, &young, &small, &busy).expect("partitioned as guarded");
                ui.muted(&guard.skip_message(wt, opts.min_age, opts.min_size));
                report.local.worktrees.push(WorktreeEntry {
                    path: path_string(&wt.path),
                    branch: wt.branch.clone(),
                    kind: WorktreeKind::Orphan,
                    status: guard.status(),
                    size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                    stale_lock: stale_locks.get(&wt.path).cloned(),
                });
            }
        }

        let has_merged = !merged.is_empty();
        let has_gone = !gone.is_empty();
        let has_orphans = !orphan_actionable.is_empty();

        // Outcome per candidate branch, filled in as the selections are
        // processed; anything left out stays `Skipped`.
        let mut branch_status: HashMap<String, ItemStatus> = HashMap::new();
        let mut selected_branches: HashSet<String> = HashSet::new();

        if !has_merged && !has_gone && !has_orphans {
            ui.muted("No merged local branches to delete.");
            if !opts.no_worktrees {
                ui.muted("No orphan worktrees to remove.");
            }
        } else {
            // --- Build the unified multiselect ---

            let mut values: Vec<String> = Vec::new();
            let mut labels: Vec<String> = Vec::new();
            let mut defaults: Vec<bool> = Vec::new();
            let mut hints: Vec<String> = Vec::new();

            // Without a forge verdict, a branch whose worktree holds
            // uncommitted changes is not pre-selected: it may be fresh work
            // rather than finished work. Only probed when it can matter.
            let dirty_set: HashSet<String> = if opts.yes || opts.no_worktrees || forge_decided {
                HashSet::new()
            } else {
                let (dirty, warnings) = dirty_branches(
                    git,
                    &candidates,
                    &wt_map,
                    &busy,
                    &young,
                    &small,
                    opts.jobs,
                    !opts.no_ignore_locks,
                );
                for message in &warnings {
                    warn(ui, &mut report, message);
                }
                dirty
            };

            // Branch candidates (with worktree path shown in label if
            // applicable). See `default_selected` for what is pre-checked.
            for branch in &candidates {
                values.push(format!("branch:{branch}"));
                let is_gone = gone_set.contains(branch);
                let pr_label = if pr_merged.contains(branch) {
                    Some("pr-merged")
                } else if pr_closed.contains(branch) {
                    Some("pr-closed")
                } else {
                    None
                };
                let is_pr = pr_label.is_some();
                let has_actionable_wt = wt_map
                    .get(branch)
                    .is_some_and(|wt| worktree_guard(wt, &young, &small, &busy).is_none());
                if !opts.no_worktrees && has_actionable_wt {
                    let wt = &wt_map[branch];
                    labels.push(format!("{branch} ({})", tilde_path(&wt.path)));
                    let mut hint = if is_gone {
                        "upstream gone + worktree".to_string()
                    } else if let Some(label) = pr_label {
                        format!("{label} + worktree")
                    } else {
                        "branch + worktree".to_string()
                    };
                    if let Some(&bytes) = sizes.get(&wt.path) {
                        hint = format!("{hint}, {}", format_bytes(bytes));
                    }
                    hints.push(hint);
                } else {
                    labels.push(branch.clone());
                    hints.push(if is_gone {
                        "upstream gone".to_string()
                    } else if let Some(label) = pr_label {
                        label.to_string()
                    } else {
                        String::new()
                    });
                }
                defaults.push(default_selected(
                    forge_decided,
                    is_pr,
                    dirty_set.contains(branch),
                ));
            }

            // Orphan worktrees.
            for wt in &orphan_actionable {
                values.push(format!("orphan-wt:{}", wt.path.display()));
                labels.push(tilde_path(&wt.path));
                let mut hint = format!(
                    "orphan worktree, branch: {}",
                    wt.branch.as_deref().unwrap_or("detached")
                );
                if let Some(&bytes) = sizes.get(&wt.path) {
                    hint = format!("{hint}, {}", format_bytes(bytes));
                }
                hints.push(hint);
                defaults.push(false);
            }

            let prompt = local_prompt(has_merged || has_gone, has_orphans);

            let selected = if opts.yes {
                // Non-interactive: take everything except deleted-upstream
                // branches, which stay opt-in behind --delete-gone.
                values
                    .iter()
                    .filter(|value| {
                        opts.delete_gone
                            || !value
                                .strip_prefix("branch:")
                                .is_some_and(|b| gone_set.contains(b))
                    })
                    .cloned()
                    .collect()
            } else {
                ui.multi_select(prompt, &values, &labels, &defaults, &hints, true)?
            };

            selected_branches = selected
                .iter()
                .filter_map(|value| value.strip_prefix("branch:").map(str::to_string))
                .collect();

            // --- Detect worktrees that would fail a plain removal ---
            //
            // Only dirty worktrees need additional authorization; backends retain branches.
            let mut problematic: Vec<String> = Vec::new();

            // Split in two: pick the worktrees worth inspecting (no git calls,
            // so it stays here), then probe them concurrently.
            let to_scan: Vec<(&String, &Worktree)> = candidates
                .iter()
                // Without worktree removal there is nothing to authorize.
                .filter(|branch| {
                    !opts.no_worktrees && selected.contains(&format!("branch:{branch}"))
                })
                .filter_map(|branch| wt_map.get(branch).map(|wt| (branch, wt)))
                .filter(|(_, wt)| worktree_guard(wt, &young, &small, &busy).is_none())
                .collect();

            // Workers report, they never print: the messages are emitted below
            // in candidate order, so `--jobs` cannot reshuffle the output.
            struct Scan {
                dirty: bool,
                warnings: Vec<Message>,
            }

            let scans = parallel::map(&to_scan, opts.jobs, |_, (_, wt)| {
                let mut warnings = Vec::new();
                let dirty = match git.worktree_dirty(&wt.path, !opts.no_ignore_locks) {
                    Ok(v) => v,
                    Err(e) => {
                        warnings.push(
                            Message::new("Could not check the status of ")
                                .path(&wt.path)
                                .text(format!(": {}", crate::message::summary(&e))),
                        );
                        // Failed inspection must never authorize removal.
                        true
                    }
                };
                Scan { dirty, warnings }
            });

            for ((branch, _), scan) in to_scan.iter().zip(scans) {
                for warning in &scan.warnings {
                    warn(ui, &mut report, warning);
                }
                if scan.dirty {
                    // Real data-loss risk: always confirm.
                    problematic.push((*branch).clone());
                }
            }

            // --- Second prompt: confirm forced removal ---
            //
            // Selected entries get the appropriate force flag(s); unselected
            // entries are skipped entirely (no worktree removal, no branch
            // deletion). `--force` drives this prompt alone: it pre-selects
            // every entry interactively, and non-interactively (`--yes`) it is
            // what decides between force-removing everything and skipping it
            // all. `--yes` on its own never destroys a dirty worktree.
            let mut force_map: HashSet<String> = HashSet::new();
            let mut skip_set: HashSet<String> = HashSet::new();
            if !problematic.is_empty() {
                let f_values = problematic.clone();
                let f_labels: Vec<String> = problematic
                    .iter()
                    .map(|b| {
                        let wt = &wt_map[b];
                        format!("{b} ({})", tilde_path(&wt.path))
                    })
                    .collect();
                let f_hints: Vec<String> = problematic
                    .iter()
                    .map(|_| "dirty or status unknown".to_string())
                    .collect();
                let f_defaults: Vec<bool> = vec![opts.force; problematic.len()];

                let f_selected = if opts.yes {
                    if opts.force {
                        f_values.clone()
                    } else {
                        Vec::new()
                    }
                } else {
                    ui.multi_select(
                        "Select worktrees to force-remove",
                        &f_values,
                        &f_labels,
                        &f_defaults,
                        &f_hints,
                        true,
                    )?
                };
                let f_selected_set: HashSet<String> = f_selected.into_iter().collect();
                for branch in &problematic {
                    if f_selected_set.contains(branch) {
                        force_map.insert(branch.clone());
                    } else {
                        let wt = &wt_map[branch];
                        skip_set.insert(branch.clone());
                        branch_status.insert(branch.clone(), ItemStatus::Skipped);
                        report.local.worktrees.push(WorktreeEntry {
                            path: path_string(&wt.path),
                            branch: Some(branch.clone()),
                            kind: WorktreeKind::Branch,
                            status: ItemStatus::Skipped,
                            size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                            stale_lock: stale_locks.get(&wt.path).cloned(),
                        });
                        warn(
                            ui,
                            &mut report,
                            Message::new("Skipping ")
                                .yellow_value(branch)
                                .text(" (")
                                .path(&wt.path)
                                .text("); worktree and branch left untouched."),
                        );
                    }
                }
            }

            // --- Process the selections ---

            // 1. Remove worktrees for selected merged branches first.
            if !opts.no_worktrees {
                let mut wt_removed = 0usize;
                let mut freed_bytes: u64 = 0;
                for branch in &candidates {
                    let key = format!("branch:{branch}");
                    if !selected.contains(&key) {
                        continue;
                    }
                    if skip_set.contains(branch) {
                        continue; // already warned above
                    }
                    if let Some(wt) = wt_map.get(branch) {
                        if worktree_guard(wt, &young, &small, &busy).is_some() {
                            continue; // already reported above
                        }
                        let force = force_map.contains(branch);
                        // Selection can take arbitrarily long; do not remove a changed checkout.
                        if let Err(e) = git.check_branch_tip(branch, &expected_tips[branch]) {
                            fail(ui, &mut report, "remove worktree for", branch, &e);
                            skip_set.insert(branch.clone());
                            branch_status.insert(branch.clone(), ItemStatus::Failed);
                            continue;
                        }
                        if let Some(mut locked) = pending_locks.remove(&wt.path) {
                            if let Some(entry) =
                                resolve_stale_lock(git, ui, &mut report, opts.dry_run, &mut locked)
                            {
                                stale_locks.insert(wt.path.clone(), entry);
                            } else {
                                // The owner may have become live since inspection.
                                skip_set.insert(branch.clone());
                                report.local.worktrees.push(WorktreeEntry {
                                    path: path_string(&wt.path),
                                    branch: wt.branch.clone(),
                                    kind: WorktreeKind::Branch,
                                    status: ItemStatus::Locked,
                                    size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                                    stale_lock: None,
                                });
                                continue;
                            }
                        }
                        if opts.dry_run {
                            dry_run_steps(
                                ui,
                                opts.hooks.before_delete_worktree.as_deref(),
                                &would_remove_worktree(&wt.path, opts.delete_worktree.as_deref()),
                                opts.hooks.after_delete_worktree.as_deref(),
                            );
                            report.local.worktrees.push(WorktreeEntry {
                                path: path_string(&wt.path),
                                branch: Some(branch.clone()),
                                kind: WorktreeKind::Branch,
                                status: ItemStatus::DryRun,
                                size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                                stale_lock: stale_locks.get(&wt.path).cloned(),
                            });
                        } else {
                            let result = ui.spinner(
                                &format!(
                                    "Removing worktree {}…",
                                    console::style(tilde_path(&wt.path)).for_stderr().cyan()
                                ),
                                || {
                                    remove_worktree(
                                        git,
                                        wt,
                                        opts.delete_worktree.as_deref(),
                                        force,
                                        !opts.no_ignore_locks,
                                        false,
                                        Some((branch, &expected_tips[branch])),
                                        &opts.hooks,
                                    )
                                },
                            );
                            let status = match result {
                                Ok(after_warning) => {
                                    if let Some(message) = after_warning {
                                        warn(ui, &mut report, message);
                                    }
                                    wt_removed += 1;
                                    if let Some(&bytes) = sizes.get(&wt.path) {
                                        freed_bytes += bytes;
                                    }
                                    ui.success(&format!(
                                        "{} removed.",
                                        console::style(tilde_path(&wt.path)).for_stderr().cyan(),
                                    ));
                                    ItemStatus::Removed
                                }
                                Err(e) => {
                                    fail_path(ui, &mut report, "remove", &wt.path, &e);
                                    // The branch may still be checked out: deleting it now would
                                    // orphan the worktree, or report the same failure twice.
                                    skip_set.insert(branch.clone());
                                    ItemStatus::Failed
                                }
                            };
                            report.local.worktrees.push(WorktreeEntry {
                                path: path_string(&wt.path),
                                branch: Some(branch.clone()),
                                kind: WorktreeKind::Branch,
                                status,
                                size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                                stale_lock: stale_locks.get(&wt.path).cloned(),
                            });
                        }
                    }
                }

                // 2. Remove selected orphan worktrees.
                for wt in &orphan_actionable {
                    let key = format!("orphan-wt:{}", wt.path.display());
                    if !selected.contains(&key) {
                        continue;
                    }
                    // A missing branch ref says nothing about uncommitted
                    // files. Failed inspection must never authorize removal.
                    let dirty = match git.orphan_worktree_dirty(&wt.path, !opts.no_ignore_locks) {
                        Ok(dirty) => dirty,
                        Err(err) => {
                            warn(
                                ui,
                                &mut report,
                                Message::new("Could not check orphan ").path(&wt.path).text(
                                    format!(
                                        ": {}; explicit force is required.",
                                        crate::message::summary(&err)
                                    ),
                                ),
                            );
                            true
                        }
                    };
                    let force = if dirty && !opts.yes {
                        !ui.multi_select(
                            "Select orphan worktrees to force-remove (unselected will be skipped)",
                            std::slice::from_ref(&key),
                            &[tilde_path(&wt.path)],
                            &[opts.force],
                            &["dirty or status unknown".to_string()],
                            true,
                        )?
                        .is_empty()
                    } else {
                        opts.force
                    };
                    if dirty && !force {
                        report.local.worktrees.push(WorktreeEntry {
                            path: path_string(&wt.path),
                            branch: wt.branch.clone(),
                            kind: WorktreeKind::Orphan,
                            status: ItemStatus::Skipped,
                            size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                            stale_lock: stale_locks.get(&wt.path).cloned(),
                        });
                        warn(
                            ui,
                            &mut report,
                            Message::new("Skipping orphan worktree ")
                                .path(&wt.path)
                                .text(": it has uncommitted changes. Inspect it, then use --force to remove it."),
                        );
                        continue;
                    }
                    if let Some(mut locked) = pending_locks.remove(&wt.path) {
                        if let Some(entry) =
                            resolve_stale_lock(git, ui, &mut report, opts.dry_run, &mut locked)
                        {
                            stale_locks.insert(wt.path.clone(), entry);
                        } else {
                            report.local.worktrees.push(WorktreeEntry {
                                path: path_string(&wt.path),
                                branch: wt.branch.clone(),
                                kind: WorktreeKind::Orphan,
                                status: ItemStatus::Locked,
                                size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                                stale_lock: None,
                            });
                            continue;
                        }
                    }
                    if opts.dry_run {
                        dry_run_steps(
                            ui,
                            opts.hooks.before_delete_worktree.as_deref(),
                            &would_remove_worktree(&wt.path, opts.delete_worktree.as_deref()),
                            opts.hooks.after_delete_worktree.as_deref(),
                        );
                        report.local.worktrees.push(WorktreeEntry {
                            path: path_string(&wt.path),
                            branch: wt.branch.clone(),
                            kind: WorktreeKind::Orphan,
                            status: ItemStatus::DryRun,
                            size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                            stale_lock: stale_locks.get(&wt.path).cloned(),
                        });
                    } else {
                        let result = ui.spinner(
                            &format!(
                                "Removing worktree {}…",
                                console::style(tilde_path(&wt.path)).for_stderr().cyan()
                            ),
                            || {
                                remove_worktree(
                                    git,
                                    wt,
                                    opts.delete_worktree.as_deref(),
                                    force,
                                    !opts.no_ignore_locks,
                                    true,
                                    None,
                                    &opts.hooks,
                                )
                            },
                        );
                        let status = match result {
                            Ok(after_warning) => {
                                if let Some(message) = after_warning {
                                    warn(ui, &mut report, message);
                                }
                                wt_removed += 1;
                                if let Some(&bytes) = sizes.get(&wt.path) {
                                    freed_bytes += bytes;
                                }
                                ui.success(&format!(
                                    "{} removed.",
                                    console::style(tilde_path(&wt.path)).for_stderr().cyan(),
                                ));
                                ItemStatus::Removed
                            }
                            Err(e) => {
                                fail_path(ui, &mut report, "remove", &wt.path, &e);
                                ItemStatus::Failed
                            }
                        };
                        report.local.worktrees.push(WorktreeEntry {
                            path: path_string(&wt.path),
                            branch: wt.branch.clone(),
                            kind: WorktreeKind::Orphan,
                            status,
                            size_kb: sizes.get(&wt.path).map(|&b| b / 1024),
                            stale_lock: stale_locks.get(&wt.path).cloned(),
                        });
                    }
                }
                report.summary.worktrees_removed = wt_removed;
                report.summary.freed_kb = freed_bytes / 1024;
                if !opts.dry_run && wt_removed > 0 {
                    ui.summary(wt_removed, "worktree", "worktrees", "removed");
                    if freed_bytes > 0 {
                        ui.freed(freed_bytes);
                    }
                }
            }

            // `--no-worktrees` keeps every worktree, and so the branches checked out in them.
            if opts.no_worktrees {
                for branch in &candidates {
                    if let Some(wt) = wt_map.get(branch)
                        && selected.contains(&format!("branch:{branch}"))
                    {
                        skip_set.insert(branch.clone());
                        ui.muted(&format!(
                            "  Skipping branch {}: it is checked out in {}, which --no-worktrees keeps.",
                            console::style(branch).for_stderr().cyan(),
                            console::style(tilde_path(&wt.path)).for_stderr().cyan()
                        ));
                    }
                }
            }

            // 3. Delete the selected branches.
            // Both backends retain refs so only the shared CAS can delete them.
            for branch in &candidates {
                let key = format!("branch:{branch}");
                if !selected.contains(&key) {
                    continue;
                }
                if skip_set.contains(branch) {
                    continue;
                }
                // A guarded worktree (locked, too young, too small) was left
                // in place and still has the branch checked out, so git would
                // refuse to delete it. Leave the branch alone too; it stays
                // `Skipped`, like the worktree already reported above.
                if wt_map
                    .get(branch)
                    .is_some_and(|wt| worktree_guard(wt, &young, &small, &busy).is_some())
                {
                    continue;
                }
                if opts.dry_run {
                    let name = console::style(branch).for_stderr().cyan();
                    let step = match opts.delete_branch.as_deref() {
                        Some(command) => {
                            format!(
                                "Would delete local branch {name} with {}.",
                                styled_command(command)
                            )
                        }
                        None => format!("Would delete local branch {name}."),
                    };
                    dry_run_steps(
                        ui,
                        opts.hooks.before_delete_branch.as_deref(),
                        &step,
                        opts.hooks.after_delete_branch.as_deref(),
                    );
                    branch_status.insert(branch.clone(), ItemStatus::DryRun);
                    continue;
                }
                // A worktree command that deleted the branch itself has done our work;
                // anything else that removed the ref is still reported by the checked path.
                let removed_with_worktree = opts.delete_worktree.is_some()
                    && wt_map.contains_key(branch)
                    && git.branch_exists(branch).is_ok_and(|exists| !exists);
                let result = if removed_with_worktree {
                    Ok(None)
                } else {
                    delete_branch(
                        git,
                        branch,
                        &expected_tips[branch],
                        opts.delete_branch.as_deref(),
                        &opts.hooks,
                    )
                };
                match result {
                    Ok(after_warning) => {
                        if let Some(message) = after_warning {
                            warn(ui, &mut report, message);
                        }
                        total_deleted += 1;
                        branch_status.insert(branch.clone(), ItemStatus::Deleted);
                    }
                    Err(e) => {
                        fail(ui, &mut report, "delete", branch, &e);
                        branch_status.insert(branch.clone(), ItemStatus::Failed);
                    }
                }
            }
            if !opts.dry_run && total_deleted > 0 {
                ui.summary(total_deleted, "local branch", "local branches", "deleted");
            }
        }

        // Record every candidate, selected or not, with its final outcome.
        for branch in &candidates {
            report.local.branches.push(LocalBranch {
                branch: branch.clone(),
                reason: if gone_set.contains(branch) {
                    BranchReason::Gone
                } else if pr_merged.contains(branch) {
                    BranchReason::PrMerged
                } else if pr_closed.contains(branch) {
                    BranchReason::PrClosed
                } else {
                    BranchReason::Merged
                },
                selected: selected_branches.contains(branch),
                status: branch_status
                    .get(branch)
                    .copied()
                    .unwrap_or(ItemStatus::Skipped),
                worktree: wt_map.get(branch).map(|wt| path_string(&wt.path)),
            });
        }
        report.summary.local_branches_deleted = total_deleted;
    }

    // ── 4. Remote branches ───────────────────────────────────────────

    report.remotes_skipped = deletion_remotes.is_none();
    if let Some(remotes) = deletion_remotes {
        for remote in &remotes {
            let merged = ui.spinner(&format!("Scanning {remote}…"), || {
                find_merged_remote(git, &filter, remote, opts.effort, opts.jobs, forge)
            })?;
            // Surfaced after the spinner: printing inside it would corrupt the
            // spinner's own line.
            for warning in &merged.warnings {
                warn(ui, &mut report, warning);
            }
            let pr_merged = merged.pr_merged;
            let pr_closed = merged.pr_closed;
            let forge_decided = merged.forge_answered;
            let expected_tips = merged.expected_tips;
            let merged = merged.candidates;

            if merged.is_empty() {
                ui.muted(&format!(
                    "No merged remote branches on {}.",
                    console::style(remote).for_stderr().cyan()
                ));
                report.remotes.push(RemoteReport {
                    remote: remote.clone(),
                    merged: Vec::new(),
                    pr_merged: Vec::new(),
                    pr_closed: Vec::new(),
                    branches: Vec::new(),
                });
                continue;
            }

            let reason_of = |branch: &String| {
                if pr_merged.contains(branch) {
                    BranchReason::PrMerged
                } else if pr_closed.contains(branch) {
                    BranchReason::PrClosed
                } else {
                    BranchReason::Merged
                }
            };
            let display: Vec<String> = merged
                .iter()
                .map(|b| match reason_of(b) {
                    BranchReason::PrMerged => format!("{remote}/{b} (pr-merged)"),
                    BranchReason::PrClosed => format!("{remote}/{b} (pr-closed)"),
                    _ => format!("{remote}/{b}"),
                })
                .collect();
            ui.heading(&format!(
                "Found {} merged remote branch(es) on {}:",
                merged.len(),
                console::style(remote).for_stderr().cyan()
            ));
            ui.bullet_list(&display);

            let to_delete = if opts.yes {
                merged.clone()
            } else {
                let defaults = remote_defaults(&merged, &pr_merged, &pr_closed, forge_decided);
                ui.multi_select(
                    "Select branches to delete",
                    &merged,
                    &display,
                    &defaults,
                    &[],
                    true,
                )?
            };
            let selected: HashSet<&String> = to_delete.iter().collect();

            let mut remote_deleted = 0usize;
            let mut entries: Vec<RemoteBranch> = Vec::new();
            for branch in &merged {
                if !selected.contains(branch) {
                    entries.push(RemoteBranch {
                        branch: branch.clone(),
                        reason: reason_of(branch),
                        status: ItemStatus::Skipped,
                    });
                    continue;
                }
                let status = if opts.dry_run {
                    ui.dry_run(&format!(
                        "Would delete {}.",
                        console::style(format!("{remote}/{branch}"))
                            .for_stderr()
                            .cyan()
                    ));
                    ItemStatus::DryRun
                } else {
                    let result = ui.spinner(&format!("Deleting {remote}/{branch}…"), || {
                        git.remote_branch_delete(remote, branch, &expected_tips[branch])
                    });
                    match result {
                        Ok(()) => {
                            remote_deleted += 1;
                            ItemStatus::Deleted
                        }
                        Err(e) => {
                            fail(ui, &mut report, "delete", &format!("{remote}/{branch}"), &e);
                            ItemStatus::Failed
                        }
                    }
                };
                entries.push(RemoteBranch {
                    branch: branch.clone(),
                    reason: reason_of(branch),
                    status,
                });
            }
            if !opts.dry_run && remote_deleted > 0 {
                ui.summary(
                    remote_deleted,
                    "remote branch",
                    "remote branches",
                    "deleted",
                );
            }
            report.summary.remote_branches_deleted += remote_deleted;
            report.remotes.push(RemoteReport {
                remote: remote.clone(),
                pr_merged: merged
                    .iter()
                    .filter(|b| pr_merged.contains(*b))
                    .cloned()
                    .collect(),
                pr_closed: merged
                    .iter()
                    .filter(|b| pr_closed.contains(*b))
                    .cloned()
                    .collect(),
                merged,
                branches: entries,
            });
        }
    }

    // ── Done ─────────────────────────────────────────────────────────

    if opts.dry_run {
        ui.muted("Dry run complete. No changes were made.");
    } else {
        ui.success("Done.");
    }

    Ok(report)
}

/// Determine fetch scope and the default deletion destinations.
pub fn effective_remotes(git: &Git, config: &Config) -> Result<Vec<String>> {
    match &config.remotes {
        Some(configured) => Ok(configured.clone()),
        None => git.remotes(),
    }
}

/// Keep deletion permission independent of the fetches needed by local cleanup.
fn deletion_remotes(
    git: &Git,
    config: &Config,
    opts: &CleanerOptions,
) -> Result<Option<Vec<String>>> {
    anyhow::ensure!(
        !opts.local_only || opts.remotes.is_empty(),
        "--local-only conflicts with --remote; choose local cleanup or explicit remote deletion"
    );
    if opts.local_only {
        return Ok(None);
    }
    if !opts.remotes.is_empty() {
        let available = git.remotes()?;
        let mut selected = Vec::new();
        for remote in &opts.remotes {
            anyhow::ensure!(
                available.contains(remote),
                Message::new("unknown remote ")
                    .value(remote)
                    .text("; run `git remote` to list available remotes")
            );
            // Repeated names must not cause duplicate deletion attempts.
            if !selected.contains(remote) {
                selected.push(remote.clone());
            }
        }
        return Ok(Some(selected));
    }
    if config.no_remote == Some(true) {
        anyhow::ensure!(
            !opts.remote_only,
            "--remote-only cannot run because wipe.noremote disables remote deletion. \
             Pass --remote <NAME> to override it for this run, or run \
             `git wipe config set noremote false` to enable it locally."
        );
        return Ok(None);
    }
    effective_remotes(git, config).map(Some)
}

/// Why git-wipe must leave a worktree alone.
///
/// Guarded worktrees are reported and skipped by the dirty scan and
/// removal loops. Their branches remain visible in the multiselect, but neither
/// the guarded worktree nor its branch can be removed. Guarded orphans are
/// omitted from selection. Sharing this decision keeps visibility from being
/// mistaken for removal eligibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorktreeGuard<'a> {
    /// It is the main worktree, which holds the repository itself.
    Main,
    /// A process still uses this checkout; PID/comm make the skip actionable.
    Busy(&'a crate::process::Process),
    /// `git worktree lock` was used on it.
    Locked,
    /// It last changed less than `--min-age` ago.
    TooYoung,
    /// It is smaller than `--min-size`.
    TooSmall,
}

impl WorktreeGuard<'_> {
    /// How the guarded worktree appears in the JSON report.
    fn status(self) -> ItemStatus {
        match self {
            Self::Main => ItemStatus::Skipped,
            Self::Busy(_) => ItemStatus::Busy,
            Self::Locked => ItemStatus::Locked,
            Self::TooYoung => ItemStatus::TooYoung,
            Self::TooSmall => ItemStatus::TooSmall,
        }
    }

    /// The informational line shown to the user.
    fn skip_message(self, wt: &Worktree, min_age: MinAge, min_size: Size) -> String {
        match self {
            Self::Main => format!(
                "  Skipping main worktree {} (branch: {}): it holds the repository. \
                 Switch it to another branch to delete this one.",
                console::style(tilde_path(&wt.path)).for_stderr().cyan(),
                wt.branch.as_deref().unwrap_or("detached")
            ),
            Self::Busy(process) => format!(
                "  Skipping busy worktree {}: pid {} ({}) is still running. Stop it, or use --force to remove anyway.",
                console::style(tilde_path(&wt.path)).for_stderr().cyan(),
                process.pid,
                process.comm
            ),
            Self::Locked => format_locked_skip_message(wt),
            Self::TooYoung => format_too_young_skip_message(wt, min_age),
            Self::TooSmall => format_too_small_skip_message(wt, min_size),
        }
    }
}

/// Whether `wt` is guarded, and why. `young` holds the paths of the worktrees
/// already found to be below the `--min-age` threshold; `small` holds those
/// below `--min-size`.
fn worktree_guard<'a>(
    wt: &Worktree,
    young: &HashSet<PathBuf>,
    small: &HashSet<PathBuf>,
    busy: &'a HashMap<PathBuf, crate::process::Process>,
) -> Option<WorktreeGuard<'a>> {
    if wt.is_main {
        Some(WorktreeGuard::Main)
    } else if wt.is_locked {
        Some(WorktreeGuard::Locked)
    } else if let Some(process) = busy.get(&wt.path) {
        Some(WorktreeGuard::Busy(process))
    } else if young.contains(&wt.path) {
        Some(WorktreeGuard::TooYoung)
    } else if small.contains(&wt.path) {
        Some(WorktreeGuard::TooSmall)
    } else {
        None
    }
}

/// Format an informational skip message for a locked worktree.
///
/// When the reason embeds a pid that is confirmed alive, the message names
/// the still-running owner instead of the raw reason alone: a dead pid never
/// reaches this function, since `run` hides such locks before consulting
/// `worktree_guard`, and [`resolve_stale_lock`] clears them once removal is authorized.
fn format_locked_skip_message(wt: &Worktree) -> String {
    let branch_label = wt.branch.as_deref().unwrap_or("detached");
    match &wt.lock_reason {
        Some(reason) => {
            if let Some(pid) = pid::extract_pid(reason)
                && pid::pid_is_alive(pid) == Some(true)
            {
                return format!(
                    "  Skipping locked worktree {} (branch: {branch_label}): \
                     owner (pid {pid}) is still running ({reason}).",
                    console::style(tilde_path(&wt.path)).for_stderr().cyan()
                );
            }
            format!(
                "  Skipping locked worktree {} (branch: {branch_label}): {reason}",
                console::style(tilde_path(&wt.path)).for_stderr().cyan()
            )
        }
        None => {
            format!(
                "  Skipping locked worktree {} (branch: {branch_label}).",
                console::style(tilde_path(&wt.path)).for_stderr().cyan()
            )
        }
    }
}

/// Check whether `wt`'s lock is stale and, if so, clear it.
///
/// A lock is stale when its reason embeds a pid ([`pid::extract_pid`]) and
/// that process is confirmed dead ([`pid::pid_is_alive`] returns
/// `Some(false)`). Any other case — no reason, no pid, a live pid, or
/// liveness that could not be determined — is left untouched: the
/// conservative default, same as an opaque lock has always been.
///
/// `--dry-run` never calls `git worktree unlock`; the worktree is still
/// treated as unlocked in memory for the rest of this run (so the eventual
/// "would remove"/"would skip" reporting is accurate), but the audit trail
/// records [`StaleLockAction::WouldUnlock`] instead of
/// [`StaleLockAction::Unlocked`]. If the real unlock fails, the worktree is
/// left locked and the failure is reported like any other failed operation.
fn resolve_stale_lock(
    git: &Git,
    ui: &Ui,
    report: &mut Report,
    dry_run: bool,
    wt: &mut Worktree,
) -> Option<StaleLock> {
    if !wt.is_locked {
        return None;
    }
    let reason = wt.lock_reason.as_deref()?;
    let pid = pid::extract_pid(reason)?;
    if pid::pid_is_alive(pid) != Some(false) {
        return None; // alive, or unknown — conservative, stays locked
    }
    let reason = reason.to_string();
    let branch_label = wt.branch.as_deref().unwrap_or("detached");

    if dry_run {
        ui.dry_run(&format!(
            "Would unlock stale lock on worktree {} (branch: {branch_label}): \
             pid {pid} is no longer running (reason: {reason}).",
            console::style(tilde_path(&wt.path)).for_stderr().cyan()
        ));
    } else if let Err(err) = git.worktree_unlock(&wt.path) {
        fail_path(ui, report, "unlock", &wt.path, &err);
        return None; // couldn't unlock: stays guarded as locked
    } else {
        ui.muted(&format!(
            "Unlocked stale lock on worktree {} (branch: {branch_label}): \
             pid {pid} is no longer running (reason: {reason}).",
            console::style(tilde_path(&wt.path)).for_stderr().cyan()
        ));
    }

    wt.is_locked = false;
    wt.lock_reason = None;
    Some(StaleLock {
        pid,
        reason,
        action: if dry_run {
            StaleLockAction::WouldUnlock
        } else {
            StaleLockAction::Unlocked
        },
    })
}

/// Format an informational skip message for a worktree below `--min-age`.
fn format_too_young_skip_message(wt: &Worktree, min_age: MinAge) -> String {
    let branch_label = wt.branch.as_deref().unwrap_or("detached");
    format!(
        "  Skipping recent worktree {} (branch: {branch_label}): changed less than {min_age} ago.",
        console::style(tilde_path(&wt.path)).for_stderr().cyan()
    )
}

/// Format an informational skip message for a worktree below `--min-size`.
fn format_too_small_skip_message(wt: &Worktree, min_size: Size) -> String {
    let branch_label = wt.branch.as_deref().unwrap_or("detached");
    format!(
        "  Skipping small worktree {} (branch: {branch_label}): smaller than {min_size}.",
        console::style(tilde_path(&wt.path)).for_stderr().cyan()
    )
}

/// The dry-run line for a worktree removal.
fn would_remove_worktree(path: &Path, command: Option<&str>) -> String {
    let path = console::style(tilde_path(path)).for_stderr().cyan();
    match command {
        Some(command) => format!(
            "Would remove worktree {path} with {}.",
            styled_command(command)
        ),
        None => format!("Would remove worktree {path}."),
    }
}

/// A configured command as a dry-run line shows it: coloured, not quoted.
fn styled_command(command: &str) -> console::StyledObject<&str> {
    console::style(command).for_stderr().cyan()
}

/// Print a dry-run preview as one line per command, in the order a real run
/// starts them, so a preview shows every command that would run.
fn dry_run_steps(ui: &Ui, before: Option<&str>, step: &str, after: Option<&str>) {
    if let Some(command) = before {
        ui.dry_run(&format!("Would run {}.", styled_command(command)));
    }
    ui.dry_run(step);
    if let Some(command) = after {
        ui.dry_run(&format!("Would run {}.", styled_command(command)));
    }
}

/// Run a before-hook. A failure stops the deletion, because the user asked for
/// the step to happen first and it did not.
fn run_before_hook(
    git: &Git,
    setting: &str,
    command: Option<&str>,
    target: user_command::Target<'_>,
) -> Result<()> {
    let Some(command) = command else {
        return Ok(());
    };
    user_command::run(
        command,
        Some(&git.main_worktree()?),
        target,
        git.is_verbose(),
    )
    .map_err(|err| {
        err.context(
            Message::new("the configured wipe.")
                .text(setting)
                .text(" hook failed, so nothing was deleted"),
        )
    })
}

/// Run an after-hook. The deletion cannot be undone, so a failure only
/// produces a warning for the caller to show.
fn run_after_hook(
    git: &Git,
    setting: &str,
    command: Option<&str>,
    target: user_command::Target<'_>,
    what: &str,
) -> Option<Message> {
    let command = command?;
    let result = git
        .main_worktree()
        .and_then(|dir| user_command::run(command, Some(&dir), target, git.is_verbose()));
    result.err().map(|err| {
        Message::new("the configured wipe.")
            .text(setting)
            .text(" hook failed after ")
            .text(what)
            .text(format!(" was deleted: {err}"))
    })
}

/// Delete a local branch with the configured command, or with Git's checked deletion.
///
/// A command runs only after the branch is confirmed unchanged since analysis,
/// and its result is verified: a command that exits 0 without deleting the
/// branch must not be reported as a deletion. It does not get the compare-and-swap
/// of Git's own path, so it receives the analyzed commit as `GIT_WIPE_TIP`.
fn delete_branch(
    git: &Git,
    branch: &str,
    tip: &str,
    command: Option<&str>,
    hooks: &Hooks,
) -> Result<Option<Message>> {
    let target = user_command::Target {
        branch: Some(branch),
        tip: Some(tip),
        ..Default::default()
    };
    // The tip check comes first so that a hook never runs for a branch that is
    // about to be left alone because it moved since analysis or is still in use.
    git.check_branch_tip(branch, tip)?;
    git.check_branch_not_checked_out(branch)?;
    run_before_hook(
        git,
        "beforeDeleteBranch",
        hooks.before_delete_branch.as_deref(),
        target,
    )?;
    if let Some(command) = command {
        // A before-hook may have moved the branch or checked it out; the command has
        // no atomic check and `git update-ref -d` accepts a checked-out branch.
        git.check_branch_tip(branch, tip)?;
        git.check_branch_not_checked_out(branch)?;
        user_command::run(
            command,
            Some(&git.main_worktree()?),
            target,
            git.is_verbose(),
        )?;
        anyhow::ensure!(
            !git.branch_exists(branch)?,
            Message::new("the configured wipe.deleteBranch command succeeded but branch ")
                .value(branch)
                .text(" still exists")
        );
    } else {
        git.branch_delete(branch, tip)?;
    }
    Ok(run_after_hook(
        git,
        "afterDeleteBranch",
        hooks.after_delete_branch.as_deref(),
        target,
        &format!("branch {branch}"),
    ))
}

/// Remove a single worktree with the configured command, or with `git worktree remove`.
///
/// When `force` is true the removal must succeed despite untracked or uncommitted
/// changes: Git gets `--force` and a command gets `GIT_WIPE_FORCE=1`. The command
/// must leave the branch alone; its deletion is always a separate checked step.
// Each argument is an independent decision made by the caller; a bundling struct would only rename them.
#[allow(clippy::too_many_arguments)]
fn remove_worktree(
    git: &Git,
    wt: &Worktree,
    command: Option<&str>,
    force: bool,
    ignore_locks: bool,
    orphan: bool,
    expected_tip: Option<(&str, &str)>,
    hooks: &Hooks,
) -> Result<Option<Message>> {
    // Recheck immediately before automatic force: a prior clean scan is not authorization
    // to discard an edit made while the user was answering prompts.
    let force = if force {
        true
    } else if orphan {
        anyhow::ensure!(
            !git.orphan_worktree_dirty(&wt.path, ignore_locks)?,
            Message::new("Worktree ")
                .value(wt.path.display())
                .text(" changed; inspect it before using --force")
        );
        // Missing HEAD requires force even for an unchanged orphan checkout.
        true
    } else {
        let changes = git.worktree_changes(&wt.path, ignore_locks)?;
        anyhow::ensure!(
            !changes.dirty,
            Message::new("Worktree ")
                .value(wt.path.display())
                .text(" changed; inspect it before using --force")
        );
        changes.changed
    };
    // Status probes can run hooks/filters; validate after them as well as before unlocking.
    if let Some((branch, expected)) = expected_tip {
        git.check_branch_tip(branch, expected)?;
    }
    let target = user_command::Target {
        worktree: Some(&wt.path),
        // An orphan records the name of a branch that no longer exists: a command must
        // fall back to the path instead of looking that branch up.
        branch: wt.branch.as_deref().filter(|_| !orphan),
        tip: expected_tip.map(|(_, tip)| tip),
        force,
    };
    run_before_hook(
        git,
        "beforeDeleteWorktree",
        hooks.before_delete_worktree.as_deref(),
        target,
    )?;
    if let Some(command) = command {
        // The command must not start inside the directory it deletes.
        user_command::run(
            command,
            Some(&git.main_worktree()?),
            target,
            git.is_verbose(),
        )?;
        // A command that exits 0 without removing the worktree must not count as a removal.
        anyhow::ensure!(
            !wt.path.exists() && !git.worktree_list()?.iter().any(|w| w.path == wt.path),
            Message::new("the configured wipe.deleteWorktree command succeeded but worktree ")
                .value(wt.path.display())
                .text(" still exists or is still registered with Git")
        );
    } else {
        git.worktree_remove(&wt.path, force)?;
    }
    Ok(run_after_hook(
        git,
        "afterDeleteWorktree",
        hooks.after_delete_worktree.as_deref(),
        target,
        &format!("worktree {}", wt.path.display()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Cleaner tests run their inspection concurrently, so the suite exercises
    /// the parallel paths rather than only the serial fallback.
    const TEST_JOBS: usize = 2;
    use std::process::Command;
    use tempfile::TempDir;

    fn default_config() -> Config {
        Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            ignore_locks: None,
            check_busy: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        }
    }

    fn opts_yes_skip_network() -> CleanerOptions {
        CleanerOptions {
            yes: true,
            force: false,
            no_ignore_locks: false,
            no_check_busy: false,
            dry_run: false,
            no_fetch: true,
            no_pull: true,
            local_only: false,
            remote_only: false,
            remotes: Vec::new(),
            no_worktrees: false,
            delete_gone: false,
            delete_worktree: None,
            config_warning: None,
            delete_branch: None,
            hooks: Hooks::default(),
            effort: Effort::Standard,
            min_age: MinAge::default(),
            min_size: Size::default(),
            show_size: false,
            jobs: TEST_JOBS,
            forge: ForgeSetting::Off,
            forge_repos: None,
        }
    }

    #[test]
    fn removal_rechecks_for_real_edits_before_automatic_force() -> Result<()> {
        let (_dir, git, path) = crate::test_helpers::init_repo_with_locked_worktree()?;
        let path = PathBuf::from(path);
        git.worktree_unlock(&path)?;
        std::fs::write(path.join("mise.lock"), "churn")?;
        assert!(!git.worktree_dirty(&path, true)?);
        let wt = git
            .worktree_list()?
            .into_iter()
            // Git resolves macOS temp-directory aliases differently from tempfile.
            .find(|wt| wt.branch.as_deref() == Some("feature/locked-wt"))
            .expect("fixture branch should have a registered worktree");
        std::fs::write(path.join("authored.txt"), "keep me")?;
        assert!(
            remove_worktree(&git, &wt, None, false, true, false, None, &Hooks::default()).is_err()
        );
        assert_eq!(
            std::fs::read_to_string(path.join("authored.txt"))?,
            "keep me"
        );
        Ok(())
    }

    #[test]
    fn run_deletes_merged_local_branches() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        let branches_before = git.local_branches()?;
        assert!(branches_before.contains(&"feature/done".to_string()));
        assert!(branches_before.contains(&"feature/wip".to_string()));

        run(&git, &config, &ui, &opts)?;

        let branches_after = git.local_branches()?;
        assert!(!branches_after.contains(&"feature/done".to_string()));
        assert!(branches_after.contains(&"feature/wip".to_string()));
        assert!(branches_after.contains(&"main".to_string()));
        Ok(())
    }

    #[test]
    fn run_dry_run_preserves_branches() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;

        let branches_before = git.local_branches()?;

        run(&git, &config, &ui, &opts)?;

        let branches_after = git.local_branches()?;
        assert_eq!(branches_before, branches_after);
        Ok(())
    }

    #[test]
    fn a_run_without_merged_branches_succeeds() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        run(&git, &config, &ui, &opts)?;
        Ok(())
    }

    /// Exercise the per-remote fetch loop with a remote that cannot be
    /// reached (its URL points to a non-existent path). The fetch must
    /// fail, but the cleaner workflow must continue and return Ok.
    #[test]
    fn run_continues_when_a_remote_fetch_fails() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        // Add a bogus remote whose URL cannot resolve. Fetching it will
        // fail with a non-network "Other" error, which is what we want
        // to exercise the failure branch of the loop.
        Command::new("git")
            .args(["remote", "add", "broken", "/this/path/does/not/exist.git"])
            .current_dir(_dir.path())
            .output()?;

        let config = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: Some(vec!["broken".to_string()]),
            no_remote: None,
            ignore_locks: None,
            check_busy: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        let ui = Ui::new();
        let opts = CleanerOptions {
            yes: true,
            force: false,
            no_ignore_locks: false,
            no_check_busy: false,
            dry_run: false,
            no_fetch: false,
            no_pull: true,
            local_only: true, // skip the remote-deletion phase
            remote_only: false,
            remotes: Vec::new(),
            no_worktrees: true,
            delete_gone: false,
            delete_worktree: None,
            config_warning: None,
            delete_branch: None,
            hooks: Hooks::default(),
            effort: Effort::Standard,
            min_age: MinAge::default(),
            min_size: Size::default(),
            show_size: false,
            jobs: TEST_JOBS,
            forge: ForgeSetting::Off,
            forge_repos: None,
        };

        // The fetch will fail but the cleaner should not bail out.
        run(&git, &config, &ui, &opts)?;
        Ok(())
    }

    #[test]
    fn run_remote_only_skips_local_deletion() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;

        run(&git, &config, &ui, &opts)?;

        let branches = git.local_branches()?;
        assert!(branches.contains(&"feature/done".to_string()));
        Ok(())
    }

    #[test]
    fn run_local_only_skips_remote_deletion() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.local_only = true;

        run(&git, &config, &ui, &opts)?;

        let branches = git.local_branches()?;
        assert!(!branches.contains(&"feature/done".to_string()));
        Ok(())
    }

    #[test]
    fn run_no_worktrees_skips_worktree_cleanup() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.no_worktrees = true;

        run(&git, &config, &ui, &opts)?;

        let branches = git.local_branches()?;
        assert!(!branches.contains(&"feature/done".to_string()));
        Ok(())
    }

    /// Options for the gone-upstream fixture: a real fetch is required for
    /// deleted-upstream detection, and the remote phase is skipped so the test
    /// only exercises local deletion.
    fn opts_yes_with_fetch() -> CleanerOptions {
        CleanerOptions {
            yes: true,
            no_fetch: false,
            no_pull: true,
            local_only: true,
            ..opts_yes_skip_network()
        }
    }

    fn worktree_of(branch: &str, path: &Path) -> (String, Worktree) {
        (
            branch.to_string(),
            Worktree {
                path: path.to_path_buf(),
                branch: Some(branch.to_string()),
                is_bare: false,
                is_main: false,
                is_locked: false,
                lock_reason: None,
            },
        )
    }

    #[test]
    fn dirty_branches_reports_only_dirty_actionable_worktrees() -> Result<()> {
        let (clean, git) = crate::test_helpers::init_repo_with_branches()?;
        let (dirty, _git) = crate::test_helpers::init_repo_with_branches()?;
        let (guarded, _git) = crate::test_helpers::init_repo_with_branches()?;
        std::fs::write(dirty.path().join("wip.txt"), "wip")?;
        std::fs::write(guarded.path().join("wip.txt"), "wip")?;

        let wt_map: HashMap<String, Worktree> = [
            worktree_of("clean", clean.path()),
            worktree_of("dirty", dirty.path()),
            worktree_of("guarded", guarded.path()),
        ]
        .into_iter()
        .collect();
        // A too-young worktree is not touched, dirty or not.
        let young: HashSet<PathBuf> = [guarded.path().to_path_buf()].into_iter().collect();
        let candidates: Vec<String> = ["clean", "dirty", "guarded", "no-worktree"]
            .map(String::from)
            .to_vec();

        let (found, warnings) = dirty_branches(
            &git,
            &candidates,
            &wt_map,
            &HashMap::new(),
            &young,
            &HashSet::new(),
            2,
            true,
        );

        assert_eq!(found, HashSet::from(["dirty".to_string()]));
        assert!(warnings.is_empty(), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn a_worktree_whose_status_cannot_be_read_counts_as_dirty() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let missing = dir.path().join("does-not-exist");
        let wt_map: HashMap<String, Worktree> =
            [worktree_of("gone", &missing)].into_iter().collect();

        let (found, warnings) = dirty_branches(
            &git,
            &["gone".to_string()],
            &wt_map,
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            1,
            true,
        );

        assert_eq!(found, HashSet::from(["gone".to_string()]));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("Could not check the status"),
            "{warnings:?}"
        );
        Ok(())
    }

    #[test]
    fn local_prompt_names_only_the_kinds_of_candidates_offered() {
        assert_eq!(local_prompt(true, false), "Select branches to delete");
        assert_eq!(
            local_prompt(true, true),
            "Select branches and worktrees to delete"
        );
        assert_eq!(
            local_prompt(false, true),
            "Select orphan worktrees to remove"
        );
    }

    #[test]
    fn remote_defaults_check_merged_and_closed_requests_with_a_forge_verdict() {
        let merged: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let pr_merged: HashSet<String> = HashSet::from(["b".to_string()]);
        let pr_closed: HashSet<String> = HashSet::from(["c".to_string()]);

        assert_eq!(
            remote_defaults(&merged, &pr_merged, &pr_closed, false),
            [true, true, true]
        );
        assert_eq!(
            remote_defaults(&merged, &pr_merged, &pr_closed, true),
            [false, true, true]
        );
    }

    #[test]
    fn with_a_forge_verdict_only_finished_request_branches_are_preselected() {
        assert!(default_selected(true, true, false));
        assert!(default_selected(true, true, true));
        assert!(!default_selected(true, false, false));
        assert!(!default_selected(true, false, true));
    }

    #[test]
    fn without_a_forge_everything_is_preselected_but_dirty_worktrees() {
        assert!(default_selected(false, false, false));
        assert!(!default_selected(false, false, true));
    }

    #[test]
    fn fetching_one_remote_does_not_authorize_another_remotes_gone_branches() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let work = dir.path().join("work");
        for args in [
            vec!["remote", "add", "other", "../origin.git"],
            vec!["config", "branch.feature/gone.remote", "other"],
        ] {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(&work)
                    .status()?
                    .success()
            );
        }
        let mut cfg = default_config();
        cfg.remotes = Some(vec!["origin".into()]);
        let mut opts = opts_yes_with_fetch();
        opts.delete_gone = true;
        let report = run(&git, &cfg, &Ui::new(), &opts)?;
        assert!(git.local_branches()?.contains(&"feature/gone".into()));
        assert!(!report.local.gone.contains(&"feature/gone".into()));
        Ok(())
    }

    #[test]
    fn per_branch_ignored_refs_are_not_fetched() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        git.set_branch_ignored("feature/alive", true)?;
        let status = Command::new("git")
            .args(["update-ref", "-d", "refs/remotes/origin/feature/alive"])
            .current_dir(dir.path().join("work"))
            .status()?;
        assert!(status.success());
        run(&git, &default_config(), &Ui::new(), &opts_yes_with_fetch())?;
        let tips = git.ref_tips("refs/remotes/origin/")?;
        assert!(!tips.contains_key("feature/alive"));
        assert!(tips.contains_key("main"));
        Ok(())
    }

    #[test]
    fn run_keeps_gone_branch_without_delete_gone() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let opts = opts_yes_with_fetch();

        run(&git, &default_config(), &Ui::new(), &opts)?;

        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/gone".to_string()),
            "a deleted upstream alone must not trigger deletion under --yes"
        );
        assert!(
            !branches.contains(&"feature/done".to_string()),
            "content-merged branches are still deleted"
        );
        Ok(())
    }

    #[test]
    fn run_delete_gone_removes_branch_with_deleted_upstream() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let mut opts = opts_yes_with_fetch();
        opts.delete_gone = true;

        run(&git, &default_config(), &Ui::new(), &opts)?;

        let branches = git.local_branches()?;
        assert!(!branches.contains(&"feature/gone".to_string()));
        assert!(
            branches.contains(&"feature/alive".to_string()),
            "branches whose upstream still exists are untouched"
        );
        assert!(branches.contains(&"main".to_string()));
        Ok(())
    }

    #[test]
    fn run_no_fetch_disables_gone_detection() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let mut opts = opts_yes_with_fetch();
        opts.no_fetch = true;
        opts.delete_gone = true;

        run(&git, &default_config(), &Ui::new(), &opts)?;

        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/gone".to_string()),
            "stale remote-tracking refs must not be trusted"
        );
        Ok(())
    }

    #[test]
    fn run_dry_run_preserves_gone_branch() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let mut opts = opts_yes_with_fetch();
        opts.delete_gone = true;
        opts.dry_run = true;

        run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(git.local_branches()?.contains(&"feature/gone".to_string()));
        Ok(())
    }

    #[test]
    fn run_delete_gone_removes_worktree_and_branch() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_gone_upstream()?;
        let work = dir.path().join("work");
        let wt_path = dir.path().join("wt-gone");
        Command::new("git")
            .args(["worktree", "add", wt_path.to_str().unwrap(), "feature/gone"])
            .current_dir(&work)
            .output()?;
        assert!(wt_path.exists());

        let mut opts = opts_yes_with_fetch();
        opts.delete_gone = true;

        run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(!wt_path.exists(), "worktree should be removed");
        assert!(!git.local_branches()?.contains(&"feature/gone".to_string()));
        Ok(())
    }

    #[test]
    fn effective_remotes_uses_config() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config_with = Config {
            check_busy: None,
            no_remote: None,
            ignore_locks: None,
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: Some(vec!["origin".to_string(), "upstream".to_string()]),
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        let remotes = effective_remotes(&git, &config_with)?;
        assert_eq!(remotes, vec!["origin", "upstream"]);

        let config_without = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            ignore_locks: None,
            check_busy: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        let remotes = effective_remotes(&git, &config_without)?;
        assert!(remotes.is_empty());
        Ok(())
    }

    #[test]
    fn run_with_worktree_for_merged_branch() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create and merge a branch
        Command::new("git")
            .args(["checkout", "-b", "feature/wt-test"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("wt.txt"), "worktree test")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "worktree feature"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/wt-test"])
            .current_dir(path)
            .output()?;

        // Create a worktree for the merged branch
        let wt_path = path.join("wt-feature");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/wt-test",
            ])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        run(&git, &config, &ui, &opts)?;

        let branches = git.local_branches()?;
        assert!(!branches.contains(&"feature/wt-test".to_string()));
        assert!(!wt_path.exists());
        Ok(())
    }

    #[test]
    fn run_skips_locked_worktree() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_locked_worktree()?;
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        let report = run(&git, &config, &ui, &opts)?;

        // The locked worktree directory should still exist
        assert!(
            std::path::Path::new(&wt_path).exists(),
            "locked worktree should not be removed"
        );

        // The branch is still checked out in the locked worktree, so it is
        // left alone along with the worktree rather than failing to delete.
        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/locked-wt".to_string()),
            "branch should survive because its locked worktree is kept"
        );
        assert!(
            report.errors.is_empty(),
            "skipping the branch must not record a failed deletion, got {:?}",
            report.errors
        );
        let entry = report
            .local
            .branches
            .iter()
            .find(|b| b.branch == "feature/locked-wt")
            .expect("branch is still reported");
        assert_eq!(entry.status, ItemStatus::Skipped);
        Ok(())
    }

    #[test]
    fn format_locked_skip_message_no_reason() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: None,
        };
        let msg = format_locked_skip_message(&wt);
        assert!(msg.contains("Skipping locked worktree"));
        assert!(msg.contains("/tmp/wt"));
        assert!(msg.contains("feature/x"));
    }

    #[test]
    fn format_locked_skip_message_with_reason() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: Some("do not touch".to_string()),
        };
        let msg = format_locked_skip_message(&wt);
        assert!(msg.contains("Skipping locked worktree"));
        assert!(msg.contains("/tmp/wt"));
        assert!(msg.contains("feature/x"));
        assert!(msg.contains("do not touch"));
    }

    #[test]
    fn format_too_young_skip_message_mentions_the_threshold() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: false,
            lock_reason: None,
        };
        let msg = format_too_young_skip_message(&wt, "2h".parse().unwrap());
        assert!(msg.contains("Skipping recent worktree"));
        assert!(msg.contains("/tmp/wt"));
        assert!(msg.contains("feature/x"));
        assert!(msg.contains("less than 2h ago"));
    }

    #[test]
    fn format_too_small_skip_message_mentions_the_threshold() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: false,
            lock_reason: None,
        };
        let msg = format_too_small_skip_message(&wt, "100M".parse().unwrap());
        assert!(msg.contains("Skipping small worktree"));
        assert!(msg.contains("/tmp/wt"));
        assert!(msg.contains("feature/x"));
        assert!(msg.contains("smaller than 100M"));
    }

    #[test]
    fn worktree_guard_prefers_locked_over_too_young() {
        let mut wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: None,
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: None,
        };
        let young: HashSet<PathBuf> = [wt.path.clone()].into_iter().collect();
        let empty: HashSet<PathBuf> = HashSet::new();

        assert_eq!(
            worktree_guard(&wt, &young, &empty, &HashMap::new()),
            Some(WorktreeGuard::Locked),
            "a lock is the more specific reason and should win"
        );

        wt.is_locked = false;
        assert_eq!(
            worktree_guard(&wt, &young, &empty, &HashMap::new()),
            Some(WorktreeGuard::TooYoung)
        );
        assert_eq!(
            worktree_guard(&wt, &HashSet::new(), &empty, &HashMap::new()),
            None
        );
    }

    #[test]
    fn worktree_guard_detects_too_small() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: None,
            is_bare: false,
            is_main: false,
            is_locked: false,
            lock_reason: None,
        };
        let small: HashSet<PathBuf> = [wt.path.clone()].into_iter().collect();

        assert_eq!(
            worktree_guard(&wt, &HashSet::new(), &small, &HashMap::new()),
            Some(WorktreeGuard::TooSmall)
        );
        assert_eq!(
            worktree_guard(&wt, &HashSet::new(), &HashSet::new(), &HashMap::new()),
            None
        );
    }

    #[test]
    fn format_locked_skip_message_mentions_a_live_owner() {
        let wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: Some(format!("pid={}", std::process::id())),
        };
        let msg = format_locked_skip_message(&wt);
        assert!(msg.contains("Skipping locked worktree"));
        assert!(
            msg.contains("is still running"),
            "message should name the still-running owner: {msg:?}"
        );
    }

    #[test]
    fn resolve_stale_lock_leaves_an_opaque_reason_locked() {
        let (_dir, git) = crate::test_helpers::init_repo().unwrap();
        let ui = Ui::new();
        let mut report = Report::new(false, Effort::default(), MinAge::default(), 1);
        let mut wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: Some("do not touch".to_string()),
        };

        let result = resolve_stale_lock(&git, &ui, &mut report, false, &mut wt);

        assert!(result.is_none());
        assert!(wt.is_locked, "an opaque reason must stay locked");
    }

    #[test]
    fn resolve_stale_lock_leaves_a_live_pid_locked() {
        let (_dir, git) = crate::test_helpers::init_repo().unwrap();
        let ui = Ui::new();
        let mut report = Report::new(false, Effort::default(), MinAge::default(), 1);
        let mut wt = Worktree {
            path: PathBuf::from("/tmp/wt"),
            branch: Some("feature/x".to_string()),
            is_bare: false,
            is_main: false,
            is_locked: true,
            lock_reason: Some(format!("pid={}", std::process::id())),
        };

        let result = resolve_stale_lock(&git, &ui, &mut report, false, &mut wt);

        assert!(result.is_none());
        assert!(wt.is_locked, "a live owner must stay locked");
    }

    #[test]
    fn resolve_stale_lock_unlocks_a_dead_pid() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_stale_locked_worktree()?;
        let ui = Ui::new();
        let mut report = Report::new(false, Effort::default(), MinAge::default(), 1);
        let mut wt = git
            .worktree_list()?
            .into_iter()
            .find(|wt| wt.path.ends_with("worktree-stale-locked"))
            .expect("the fixture worktree must be listed");
        assert!(wt.is_locked, "fixture worktree should start locked");

        let result = resolve_stale_lock(&git, &ui, &mut report, false, &mut wt);

        let entry = result.expect("a dead pid must be recognised as stale");
        assert_eq!(entry.pid, crate::test_helpers::DEAD_PID);
        assert_eq!(entry.action, StaleLockAction::Unlocked);
        assert!(!wt.is_locked);
        assert!(wt.lock_reason.is_none());

        // The real git state must be unlocked too.
        let after = git.worktree_list()?;
        assert!(
            after
                .iter()
                .any(|wt| wt.path.ends_with("worktree-stale-locked") && !wt.is_locked),
            "the real worktree lock should have been removed"
        );

        let _ = wt_path;
        Ok(())
    }

    #[test]
    fn resolve_stale_lock_dry_run_does_not_unlock() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_stale_locked_worktree()?;
        let ui = Ui::new();
        let mut report = Report::new(true, Effort::default(), MinAge::default(), 1);
        let mut wt = git
            .worktree_list()?
            .into_iter()
            .find(|wt| wt.path.ends_with("worktree-stale-locked"))
            .expect("the fixture worktree must be listed");

        let result = resolve_stale_lock(&git, &ui, &mut report, true, &mut wt);

        let entry = result.expect("a dead pid must be recognised as stale");
        assert_eq!(entry.action, StaleLockAction::WouldUnlock);
        assert!(
            !wt.is_locked,
            "in-memory copy is treated as unlocked so the rest of the dry run reports accurately"
        );

        // The real git state must be untouched.
        let after = git.worktree_list()?;
        assert!(
            after
                .iter()
                .any(|wt| wt.path.ends_with("worktree-stale-locked") && wt.is_locked),
            "--dry-run must never actually unlock"
        );

        let _ = wt_path;
        Ok(())
    }

    /// Repo with `feature/merged` merged into `main` and a worktree on it.
    /// The worktree is brand new, so any non-zero `--min-age` protects it.
    fn init_repo_with_merged_worktree(name: &str) -> Result<(TempDir, Git, PathBuf)> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path().to_path_buf();

        for args in [
            vec!["checkout", "-b", "feature/merged"],
            vec!["commit", "--allow-empty", "-m", "merged work"],
            vec!["checkout", "main"],
            vec!["merge", "feature/merged", "--no-edit"],
        ] {
            Command::new("git")
                .args(&args)
                .current_dir(&path)
                .output()?;
        }

        let wt_path = path.join(name);
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/merged",
            ])
            .current_dir(&path)
            .output()?;

        let git = Git::with_workdir(false, &path);
        Ok((dir, git, wt_path))
    }

    #[test]
    fn run_skips_young_worktree() -> Result<()> {
        let (_dir, git, wt_path) = init_repo_with_merged_worktree("wt-young")?;

        let opts = CleanerOptions {
            min_age: "1h".parse()?,
            ..opts_yes_skip_network()
        };
        run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(
            wt_path.exists(),
            "a worktree created seconds ago must survive --min-age 1h"
        );
        Ok(())
    }

    #[test]
    fn run_removes_worktree_with_zero_min_age() -> Result<()> {
        let (_dir, git, wt_path) = init_repo_with_merged_worktree("wt-old-enough")?;

        // The default: the guard is disabled and behaviour is unchanged.
        run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        assert!(!wt_path.exists(), "the worktree should have been removed");
        Ok(())
    }

    #[test]
    fn run_reports_a_young_worktree_as_too_young() -> Result<()> {
        let (_dir, git, wt_path) = init_repo_with_merged_worktree("wt-young-report")?;

        let opts = CleanerOptions {
            min_age: "1h".parse()?,
            ..opts_yes_skip_network()
        };
        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        // Matched on the branch, not the path: macOS resolves the temp dir
        // through /private, so git reports a different string than the fixture
        // holds.
        let entry = report
            .local
            .worktrees
            .iter()
            .find(|w| w.branch.as_deref() == Some("feature/merged"))
            .expect("the young worktree should be reported");
        assert_eq!(entry.status, ItemStatus::TooYoung);
        assert_eq!(entry.kind, WorktreeKind::Branch);
        assert!(wt_path.exists());
        assert_eq!(report.min_age, "1h".parse()?);
        assert_eq!(report.summary.worktrees_removed, 0);
        Ok(())
    }

    #[test]
    fn run_skips_young_orphan_worktree() -> Result<()> {
        let (dir, _git, wt_path) = init_repo_with_merged_worktree("wt-young-orphan")?;
        let path = dir.path();

        // Drop the branch ref so the worktree becomes an orphan.
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/merged"])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let opts = CleanerOptions {
            min_age: "1h".parse()?,
            ..opts_yes_skip_network()
        };
        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(wt_path.exists(), "young orphan worktree should survive");
        let entry = report
            .local
            .worktrees
            .iter()
            .find(|w| w.branch.as_deref() == Some("feature/merged"))
            .expect("the young orphan should be reported");
        assert_eq!(entry.status, ItemStatus::TooYoung);
        assert_eq!(entry.kind, WorktreeKind::Orphan);
        Ok(())
    }

    #[test]
    fn run_ignores_min_age_when_worktree_cleanup_is_disabled() -> Result<()> {
        let (_dir, git, wt_path) = init_repo_with_merged_worktree("wt-no-worktrees")?;

        let opts = CleanerOptions {
            min_age: "1h".parse()?,
            no_worktrees: true,
            ..opts_yes_skip_network()
        };
        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        // --no-worktrees leaves worktrees alone entirely, and nothing is
        // reported about them: the guard never runs.
        assert!(wt_path.exists());
        assert!(report.local.worktrees.is_empty());
        Ok(())
    }

    #[test]
    fn run_handles_orphan_worktrees() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a branch and a worktree for it
        Command::new("git")
            .args(["checkout", "-b", "feature/orphan"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("orphan.txt"), "orphan")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "orphan feature"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/orphan"])
            .current_dir(path)
            .output()?;

        let wt_path = path.join("wt-orphan");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/orphan",
            ])
            .current_dir(path)
            .output()?;

        // Delete the branch ref, making the worktree orphaned
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/orphan"])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        // The run should complete without error — even though `git worktree
        // remove` fails (the worktree appears dirty after its branch ref is
        // deleted), the error is caught and logged as a warning.
        run(&git, &config, &ui, &opts)?;
        Ok(())
    }

    #[test]
    fn run_removes_clean_orphan_worktree() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a branch at the same commit as main (no diverging content)
        Command::new("git")
            .args(["branch", "feature/clean-orphan"])
            .current_dir(path)
            .output()?;

        let wt_path = path.join("wt-clean-orphan");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/clean-orphan",
            ])
            .current_dir(path)
            .output()?;

        // Delete the branch ref, making the worktree orphaned.
        // Since the worktree content matches the commit, it is clean
        // and `git worktree remove` will succeed.
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/clean-orphan"])
            .current_dir(path)
            .output()?;

        assert!(wt_path.exists(), "worktree should exist before cleanup");

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        run(&git, &config, &ui, &opts)?;

        assert!(!wt_path.exists(), "clean orphan worktree should be removed");
        Ok(())
    }

    #[test]
    fn run_skips_locked_orphan_worktree() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a branch and worktree, then merge the branch
        Command::new("git")
            .args(["checkout", "-b", "feature/locked-orphan"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("locked-orphan.txt"), "locked orphan")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "locked orphan feature"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/locked-orphan"])
            .current_dir(path)
            .output()?;

        let wt_path = path.join("wt-locked-orphan");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/locked-orphan",
            ])
            .current_dir(path)
            .output()?;

        // Lock the worktree
        Command::new("git")
            .args(["worktree", "lock", wt_path.to_str().unwrap()])
            .current_dir(path)
            .output()?;

        // Delete the branch ref, making the worktree orphaned
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/locked-orphan"])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        run(&git, &config, &ui, &opts)?;

        // The locked orphan worktree should still exist
        assert!(
            wt_path.exists(),
            "locked orphan worktree should not be removed"
        );
        Ok(())
    }

    #[test]
    fn run_removes_multiple_worktrees_with_merged_branches() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create and merge two branches, each with a worktree
        for name in &["feature/wt-a", "feature/wt-b"] {
            Command::new("git")
                .args(["checkout", "-b", name])
                .current_dir(path)
                .output()?;
            std::fs::write(path.join(format!("{}.txt", name.replace('/', "-"))), name)?;
            Command::new("git")
                .args(["add", "."])
                .current_dir(path)
                .output()?;
            Command::new("git")
                .args(["commit", "-m", &format!("{name} feature")])
                .current_dir(path)
                .output()?;
            Command::new("git")
                .args(["checkout", "main"])
                .current_dir(path)
                .output()?;
            Command::new("git")
                .args(["merge", name])
                .current_dir(path)
                .output()?;
        }

        let wt_a = path.join("wt-a");
        Command::new("git")
            .args(["worktree", "add", wt_a.to_str().unwrap(), "feature/wt-a"])
            .current_dir(path)
            .output()?;

        let wt_b = path.join("wt-b");
        Command::new("git")
            .args(["worktree", "add", wt_b.to_str().unwrap(), "feature/wt-b"])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        // Both worktrees and branches should exist before cleanup
        assert!(wt_a.exists());
        assert!(wt_b.exists());
        let branches_before = git.local_branches()?;
        assert!(branches_before.contains(&"feature/wt-a".to_string()));
        assert!(branches_before.contains(&"feature/wt-b".to_string()));

        run(&git, &config, &ui, &opts)?;

        // Both worktrees should be removed along with the branches
        assert!(!wt_a.exists(), "worktree A should be removed");
        assert!(!wt_b.exists(), "worktree B should be removed");
        let branches_after = git.local_branches()?;
        assert!(!branches_after.contains(&"feature/wt-a".to_string()));
        assert!(!branches_after.contains(&"feature/wt-b".to_string()));
        assert!(branches_after.contains(&"main".to_string()));
        Ok(())
    }

    #[test]
    fn run_dry_run_preserves_worktrees() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create and merge a branch with a worktree
        Command::new("git")
            .args(["checkout", "-b", "feature/wt-dry"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("dry.txt"), "dry run")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "dry run feature"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/wt-dry"])
            .current_dir(path)
            .output()?;

        let wt_path = path.join("wt-dry");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/wt-dry",
            ])
            .current_dir(path)
            .output()?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;

        run(&git, &config, &ui, &opts)?;

        // Dry run should preserve both worktree and branch
        assert!(wt_path.exists(), "worktree should survive dry run");
        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/wt-dry".to_string()),
            "branch should survive dry run"
        );
        Ok(())
    }

    #[test]
    fn run_unified_cleanup_branches_and_orphan_worktrees() -> Result<()> {
        // This test verifies that merged branches (with worktrees) and orphan
        // worktrees are all cleaned up in a single unified pass (no separate
        // orphan worktree phase).
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a merged branch with a worktree
        Command::new("git")
            .args(["checkout", "-b", "feature/with-wt"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("with-wt.txt"), "branch with worktree")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "feature with worktree"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/with-wt"])
            .current_dir(path)
            .output()?;

        let branch_wt_path = path.join("wt-branch");
        Command::new("git")
            .args([
                "worktree",
                "add",
                branch_wt_path.to_str().unwrap(),
                "feature/with-wt",
            ])
            .current_dir(path)
            .output()?;

        // Create a branch with a worktree, then orphan it by deleting the branch ref
        Command::new("git")
            .args(["branch", "feature/orphan-wt"])
            .current_dir(path)
            .output()?;

        let orphan_wt_path = path.join("wt-orphan");
        Command::new("git")
            .args([
                "worktree",
                "add",
                orphan_wt_path.to_str().unwrap(),
                "feature/orphan-wt",
            ])
            .current_dir(path)
            .output()?;

        // Delete the branch ref to make the worktree orphaned
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/orphan-wt"])
            .current_dir(path)
            .output()?;

        // Verify setup
        assert!(branch_wt_path.exists(), "branch worktree should exist");
        assert!(orphan_wt_path.exists(), "orphan worktree should exist");
        let branches_before = Git::with_workdir(false, path).local_branches()?;
        assert!(branches_before.contains(&"feature/with-wt".to_string()));

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let opts = opts_yes_skip_network();

        run(&git, &config, &ui, &opts)?;

        // The merged branch and its worktree should be removed
        assert!(
            !branch_wt_path.exists(),
            "branch worktree should be removed"
        );
        let branches_after = git.local_branches()?;
        assert!(
            !branches_after.contains(&"feature/with-wt".to_string()),
            "merged branch should be deleted"
        );

        // The orphan worktree should also be removed (unified with the branch pass)
        assert!(
            !orphan_wt_path.exists(),
            "orphan worktree should be removed in the unified pass"
        );

        Ok(())
    }

    #[test]
    fn run_no_worktrees_skips_orphan_cleanup() -> Result<()> {
        // When --no-worktrees is set, orphan worktrees should not be touched
        // even though they share the same phase as branch deletion.
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a branch with a worktree, then orphan it
        Command::new("git")
            .args(["branch", "feature/orphan-skip"])
            .current_dir(path)
            .output()?;

        let orphan_wt_path = path.join("wt-orphan-skip");
        Command::new("git")
            .args([
                "worktree",
                "add",
                orphan_wt_path.to_str().unwrap(),
                "feature/orphan-skip",
            ])
            .current_dir(path)
            .output()?;

        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/orphan-skip"])
            .current_dir(path)
            .output()?;

        assert!(orphan_wt_path.exists(), "orphan worktree should exist");

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.no_worktrees = true;

        run(&git, &config, &ui, &opts)?;

        // Orphan worktree should survive because --no-worktrees was set
        assert!(
            orphan_wt_path.exists(),
            "orphan worktree should survive with --no-worktrees"
        );
        Ok(())
    }

    #[test]
    fn run_dry_run_preserves_orphan_worktrees() -> Result<()> {
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a branch with a worktree, then orphan it
        Command::new("git")
            .args(["branch", "feature/orphan-dry"])
            .current_dir(path)
            .output()?;

        let orphan_wt_path = path.join("wt-orphan-dry");
        Command::new("git")
            .args([
                "worktree",
                "add",
                orphan_wt_path.to_str().unwrap(),
                "feature/orphan-dry",
            ])
            .current_dir(path)
            .output()?;

        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/orphan-dry"])
            .current_dir(path)
            .output()?;

        assert!(orphan_wt_path.exists());

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;

        run(&git, &config, &ui, &opts)?;

        // Dry run should preserve the orphan worktree
        assert!(
            orphan_wt_path.exists(),
            "orphan worktree should survive dry run"
        );
        Ok(())
    }

    #[test]
    fn run_force_removes_dirty_worktree_with_yes_and_force() -> Result<()> {
        // With opts.yes + opts.force, the force-confirmation prompt is
        // auto-accepted, so a merged branch whose worktree contains an
        // untracked file is removed.
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a merged branch
        Command::new("git")
            .args(["checkout", "-b", "feature/dirty-wt"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("dirty.txt"), "dirty feature")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "dirty feature"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/dirty-wt"])
            .current_dir(path)
            .output()?;

        // Add a worktree for the merged branch
        let wt_path = path.join("wt-dirty");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/dirty-wt",
            ])
            .current_dir(path)
            .output()?;

        // Make the worktree dirty by adding an untracked file
        std::fs::write(wt_path.join("untracked.log"), "noise")?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.force = true;

        run(&git, &config, &ui, &opts)?;

        assert!(!wt_path.exists(), "dirty worktree should be force-removed");
        let branches = git.local_branches()?;
        assert!(
            !branches.contains(&"feature/dirty-wt".to_string()),
            "branch should be deleted after worktree force-removal"
        );
        Ok(())
    }

    #[test]
    fn run_yes_without_force_skips_dirty_worktree() -> Result<()> {
        // --yes accepts the deletions git-wipe proposed, but it must not
        // silently destroy uncommitted work: without --force the dirty
        // worktree and its branch are left untouched and reported as skipped.
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        crate::test_helpers::git_in(path, &["checkout", "-b", "feature/keep-dirty"])?;
        std::fs::write(path.join("dirty.txt"), "dirty feature")?;
        commit_all(path, "dirty feature")?;
        crate::test_helpers::git_in(path, &["checkout", "main"])?;
        crate::test_helpers::git_in(path, &["merge", "feature/keep-dirty"])?;

        let wt_path = path.join("wt-keep-dirty");
        crate::test_helpers::git_in(
            path,
            &[
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/keep-dirty",
            ],
        )?;
        std::fs::write(wt_path.join("untracked.log"), "noise")?;

        let git = Git::with_workdir(false, path);
        let opts = opts_yes_skip_network();
        assert!(!opts.force);

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(
            wt_path.exists(),
            "dirty worktree must survive --yes without --force"
        );
        assert!(
            git.local_branches()?
                .contains(&"feature/keep-dirty".to_string()),
            "branch of a skipped worktree must survive"
        );
        assert!(
            report.local.worktrees.iter().any(|w| {
                w.branch.as_deref() == Some("feature/keep-dirty") && w.status == ItemStatus::Skipped
            }),
            "skipped worktree should be reported: {:?}",
            report.local.worktrees
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("feature/keep-dirty")),
            "a warning should explain the skip: {:?}",
            report.warnings
        );
        Ok(())
    }

    #[test]
    fn run_dry_run_dirty_worktree_not_removed() -> Result<()> {
        // With dry-run, even force-removal candidates are preserved
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create a merged branch
        Command::new("git")
            .args(["checkout", "-b", "feature/dry-dirty"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("file.txt"), "content")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "add file"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/dry-dirty"])
            .current_dir(path)
            .output()?;

        // Create worktree with dirty content
        let wt_path = path.join("wt-dry-dirty");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/dry-dirty",
            ])
            .current_dir(path)
            .output()?;
        std::fs::write(wt_path.join("dirty.log"), "untracked")?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;
        opts.force = true;

        run(&git, &config, &ui, &opts)?;

        // Worktree and branch should survive dry-run
        assert!(wt_path.exists(), "dirty worktree should survive dry-run");
        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/dry-dirty".to_string()),
            "branch should survive dry-run"
        );
        Ok(())
    }

    #[test]
    fn run_modified_file_in_merged_worktree() -> Result<()> {
        // Test that a merged branch's worktree with a modified (not untracked)
        // file is detected as dirty and force-removed with opts.force
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Create and commit a tracked file
        std::fs::write(path.join("tracked.txt"), "v1")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "initial commit"])
            .current_dir(path)
            .output()?;

        // Create and merge a feature branch
        Command::new("git")
            .args(["checkout", "-b", "feature/modified"])
            .current_dir(path)
            .output()?;
        std::fs::write(path.join("tracked.txt"), "v2")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "feature change"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(path)
            .output()?;
        Command::new("git")
            .args(["merge", "feature/modified"])
            .current_dir(path)
            .output()?;

        // Create a worktree for the merged branch
        let wt_path = path.join("wt-modified");
        Command::new("git")
            .args([
                "worktree",
                "add",
                wt_path.to_str().unwrap(),
                "feature/modified",
            ])
            .current_dir(path)
            .output()?;

        // Modify a tracked file in the worktree (dirty state)
        std::fs::write(wt_path.join("tracked.txt"), "v3")?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        opts.force = true;

        run(&git, &config, &ui, &opts)?;

        // Dirty worktree and branch should be force-removed with opts.force
        assert!(
            !wt_path.exists(),
            "modified worktree should be force-removed with opts.force"
        );
        let branches = git.local_branches()?;
        assert!(
            !branches.contains(&"feature/modified".to_string()),
            "branch of modified worktree should be deleted"
        );
        Ok(())
    }

    /// Helper: stage and commit `path`'s tracked files with the given message.
    fn commit_all(path: &Path, msg: &str) -> Result<()> {
        crate::test_helpers::git_in(path, &["add", "-A"])?;
        crate::test_helpers::git_in(path, &["commit", "-m", msg])?;
        Ok(())
    }

    /// Create a squash-merged feature branch + worktree. Returns the
    /// worktree path. Squash-merge produces a target commit whose SHA
    /// differs from the feature tip, so `branch_has_unmerged_commits`
    /// (raw reachability) reports the branch as unmerged, while
    /// `find_merged_local` still detects it via diff/patch-id.
    fn make_squash_merged_with_worktree(
        path: &Path,
        branch: &str,
        wt_dirname: &str,
    ) -> Result<PathBuf> {
        use crate::test_helpers::git_in;

        git_in(path, &["checkout", "-b", branch])?;
        std::fs::write(path.join(format!("{wt_dirname}.txt")), "feature work")?;
        commit_all(path, &format!("{branch}: feature work"))?;
        git_in(path, &["checkout", "main"])?;
        git_in(path, &["merge", "--squash", branch])?;
        commit_all(path, &format!("squash {branch}"))?;

        let wt_path = path.join(wt_dirname);
        git_in(
            path,
            &["worktree", "add", wt_path.to_str().unwrap(), branch],
        )?;
        Ok(wt_path)
    }

    #[test]
    fn run_previews_squash_merged_worktrees_without_an_extra_prompt() -> Result<()> {
        // Clean squash merges need no extra authorization just because ancestry differs.
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        // Seed an initial commit on main so squash-merge has a parent.
        std::fs::write(path.join("seed.txt"), "seed")?;
        commit_all(path, "seed")?;

        let wt_path = make_squash_merged_with_worktree(path, "feature/squashed", "wt-squashed")?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        // A command that fails if it runs proves the dry run never executes it.
        opts.delete_worktree = Some("exit 1".to_string());
        opts.dry_run = true;

        run(&git, &config, &ui, &opts)?;

        // Dry-run preserves everything.
        assert!(wt_path.exists(), "worktree should survive dry-run");
        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/squashed".to_string()),
            "branch should survive dry-run"
        );
        Ok(())
    }

    #[test]
    fn run_keeps_dirty_squash_merged_worktrees_without_explicit_force() -> Result<()> {
        // Merge evidence authorizes deleting commits, never uncommitted files.
        let (dir, _git) = crate::test_helpers::init_repo()?;
        let path = dir.path();

        std::fs::write(path.join("seed.txt"), "seed")?;
        commit_all(path, "seed")?;

        let wt_path =
            make_squash_merged_with_worktree(path, "feature/dirty-squashed", "wt-dirty-squashed")?;
        // Make it dirty (untracked file).
        std::fs::write(wt_path.join("untracked.log"), "noise")?;

        let git = Git::with_workdir(false, path);
        let config = default_config();
        let ui = Ui::new();
        let mut opts = opts_yes_skip_network();
        // A command that fails if it runs proves the dry run never executes it.
        opts.delete_worktree = Some("exit 1".to_string());
        opts.dry_run = true;

        run(&git, &config, &ui, &opts)?;

        // Dry-run: branch and worktree preserved.
        assert!(wt_path.exists(), "dirty worktree should survive dry-run");
        let branches = git.local_branches()?;
        assert!(
            branches.contains(&"feature/dirty-squashed".to_string()),
            "branch should survive dry-run"
        );
        Ok(())
    }

    // The configured commands run through `sh`, so these tests are Unix-only.
    #[cfg(unix)]
    #[test]
    fn a_worktree_command_removes_the_worktree_and_git_wipe_still_deletes_the_branch() -> Result<()>
    {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.delete_worktree = Some("git worktree remove \"$GIT_WIPE_WORKTREE\"".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!Path::new(&wt_path).exists());
        assert!(!git.branch_exists("feature/wt")?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_worktree_command_that_removes_nothing_is_reported_as_a_failure() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.delete_worktree = Some("true".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(report.summary.errors >= 1);
        assert_eq!(report.summary.worktrees_removed, 0);
        assert!(Path::new(&wt_path).exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_branch_command_receives_the_branch_and_the_analyzed_tip() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let mut opts = opts_yes_skip_network();
        opts.delete_branch =
            Some("git update-ref -d \"refs/heads/$GIT_WIPE_BRANCH\" \"$GIT_WIPE_TIP\"".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!git.branch_exists("feature/done")?);
        assert_eq!(report.local.branches[0].status, ItemStatus::Deleted);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_branch_command_that_deletes_nothing_is_reported_as_a_failure() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let mut opts = opts_yes_skip_network();
        opts.delete_branch = Some("true".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 1);
        assert!(git.branch_exists("feature/done")?);
        assert_eq!(report.local.branches[0].status, ItemStatus::Failed);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_dry_run_never_runs_the_configured_commands() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;
        opts.delete_worktree = Some("exit 1".to_string());
        opts.delete_branch = Some("exit 1".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0);
        assert!(Path::new(&wt_path).exists());
        assert!(git.branch_exists("feature/wt")?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn the_main_worktree_is_never_handed_to_a_configured_command() -> Result<()> {
        use crate::test_helpers::git_in;
        for unborn in [false, true] {
            let (dir, _git) = crate::test_helpers::init_repo()?;
            let main = dir.path();
            git_in(main, &["branch", "topic"])?;
            if unborn {
                // A branch without commits has no ref, exactly like an orphan's.
                git_in(main, &["checkout", "--orphan", "topic-unborn"])?;
            } else {
                git_in(main, &["checkout", "topic"])?;
            }
            let linked = main.join("linked");
            git_in(main, &["worktree", "add", linked.to_str().unwrap(), "main"])?;
            let marker = main.join("command-ran");
            let mut opts = opts_yes_skip_network();
            opts.force = true;
            opts.no_check_busy = true;
            opts.delete_worktree = Some(format!("touch '{}'", marker.display()));

            let report = run(
                &Git::with_workdir(false, &linked),
                &default_config(),
                &Ui::new(),
                &opts,
            )?;

            assert!(!marker.exists(), "unborn={unborn}");
            assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
            assert_eq!(report.summary.worktrees_removed, 0);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn an_orphan_worktree_command_receives_the_path_but_no_branch() -> Result<()> {
        let (dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        crate::test_helpers::git_in(dir.path(), &["update-ref", "-d", "refs/heads/feature/wt"])?;
        let log = tempfile::NamedTempFile::new()?;
        let mut opts = opts_yes_skip_network();
        opts.force = true;
        opts.delete_worktree = Some(format!(
            "printf '%s' \"${{GIT_WIPE_BRANCH-unset}}\" > '{}'; git worktree remove --force \"$GIT_WIPE_WORKTREE\"",
            log.path().display()
        ));

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!Path::new(&wt_path).exists());
        assert_eq!(std::fs::read_to_string(log.path())?, "unset");
        Ok(())
    }

    #[test]
    fn skipping_a_dirty_orphan_worktree_is_explained() -> Result<()> {
        let (dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        crate::test_helpers::git_in(dir.path(), &["update-ref", "-d", "refs/heads/feature/wt"])?;
        std::fs::write(Path::new(&wt_path).join("draft.txt"), "keep me")?;

        let report = run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        assert!(Path::new(&wt_path).exists());
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("Skipping orphan worktree") && w.contains("--force")),
            "{:?}",
            report.warnings
        );
        Ok(())
    }

    #[test]
    fn a_dry_run_does_not_announce_removing_a_worktree_it_cannot_inspect() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        // Git still registers the worktree, but can no longer read its status.
        std::fs::remove_file(Path::new(&wt_path).join(".git"))?;
        std::fs::write(Path::new(&wt_path).join(".git"), "gitdir: /nonexistent")?;
        for dry_run in [true, false] {
            let mut opts = opts_yes_skip_network();
            opts.dry_run = dry_run;

            let report = run(&git, &default_config(), &Ui::new(), &opts)?;

            assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
            assert_eq!(report.local.worktrees[0].status, ItemStatus::Skipped);
            assert!(git.branch_exists("feature/wt")?);
        }
        Ok(())
    }

    // ── Hooks ────────────────────────────────────────────────────────

    /// A shell command that appends `label` and the worktree/branch variables to `log`.
    #[cfg(unix)]
    fn logging_hook(label: &str, log: &Path) -> String {
        format!(
            "printf '%s|%s|%s\\n' {label} \"${{GIT_WIPE_WORKTREE-}}\" \"${{GIT_WIPE_BRANCH-}}\" >> '{}'",
            log.display()
        )
    }

    #[cfg(unix)]
    #[test]
    fn worktree_hooks_run_around_git_own_removal_with_the_worktree_environment() -> Result<()> {
        let (dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let log = dir.path().parent().unwrap().join("hooks-order.log");
        let _ = std::fs::remove_file(&log);
        let mut opts = opts_yes_skip_network();
        opts.hooks.before_delete_worktree = Some(logging_hook("before", &log));
        opts.hooks.after_delete_worktree = Some(logging_hook("after", &log));

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!Path::new(&wt_path).exists());
        let logged = std::fs::read_to_string(&log)?;
        let _ = std::fs::remove_file(&log);
        let lines: Vec<_> = logged.lines().collect();
        assert_eq!(lines.len(), 2, "{logged}");
        assert!(
            lines[0].starts_with("before|") && lines[0].ends_with("|feature/wt"),
            "{logged}"
        );
        assert!(
            lines[1].starts_with("after|") && lines[1].contains(wt_path.as_str()),
            "{logged}"
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_before_hook_leaves_the_worktree_and_its_branch_in_place() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.hooks.before_delete_worktree = Some("echo refused >&2; exit 1".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        // One failure is reported once: the branch deletion is not even attempted.
        assert_eq!(report.summary.errors, 1, "{:?}", report.errors);
        // The user needs the hook's own output to fix it.
        let details = report.errors[0].details.join("\n");
        assert!(details.contains("exited with status 1"), "{details}");
        assert!(details.contains("refused"), "{details}");
        assert_eq!(report.summary.worktrees_removed, 0);
        assert!(Path::new(&wt_path).exists());
        assert!(git.branch_exists("feature/wt")?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_branch_command_never_deletes_a_branch_whose_worktree_was_kept() -> Result<()> {
        for (removal, no_worktrees, dry_run, errors) in [
            ("exit 1", false, false, 1),
            ("true", true, false, 0),
            ("true", true, true, 0),
        ] {
            let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
            let mut opts = opts_yes_skip_network();
            opts.no_worktrees = no_worktrees;
            opts.dry_run = dry_run;
            opts.delete_worktree = Some(removal.to_string());
            // Unlike `git branch -d`, this command accepts a checked-out branch.
            opts.delete_branch =
                Some("git update-ref -d \"refs/heads/$GIT_WIPE_BRANCH\"".to_string());

            let report = run(&git, &default_config(), &Ui::new(), &opts)?;

            assert_eq!(report.summary.errors, errors, "{:?}", report.errors);
            assert!(Path::new(&wt_path).exists());
            assert!(git.branch_exists("feature/wt")?);
            let entry = report
                .local
                .branches
                .iter()
                .find(|b| b.branch == "feature/wt")
                .expect("the kept branch should still be reported");
            assert_eq!(entry.status, ItemStatus::Skipped);
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_branch_checked_out_by_a_before_hook_is_not_deleted_by_the_command() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let linked = dir.path().join("late-checkout");
        let mut opts = opts_yes_skip_network();
        opts.hooks.before_delete_branch = Some(format!(
            "git worktree add '{}' \"$GIT_WIPE_BRANCH\"",
            linked.display()
        ));
        opts.delete_branch = Some("git update-ref -d \"refs/heads/$GIT_WIPE_BRANCH\"".to_string());

        run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(git.branch_exists("feature/done")?);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_after_hook_warns_and_the_worktree_still_counts_as_removed() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.hooks.after_delete_worktree = Some("echo late >&2; exit 1".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert_eq!(report.summary.worktrees_removed, 1);
        assert!(!Path::new(&wt_path).exists());
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("afterDeleteWorktree")),
            "{:?}",
            report.warnings
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn worktree_hooks_also_wrap_a_configured_delete_worktree_command() -> Result<()> {
        let (dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let log = dir.path().parent().unwrap().join("hooks-command.log");
        let _ = std::fs::remove_file(&log);
        let mut opts = opts_yes_skip_network();
        opts.delete_worktree = Some("git worktree remove \"$GIT_WIPE_WORKTREE\"".to_string());
        opts.hooks.before_delete_worktree = Some(logging_hook("before", &log));
        opts.hooks.after_delete_worktree = Some(logging_hook("after", &log));

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!Path::new(&wt_path).exists());
        let logged = std::fs::read_to_string(&log)?;
        let _ = std::fs::remove_file(&log);
        assert_eq!(logged.lines().count(), 2, "{logged}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn branch_hooks_run_around_the_checked_deletion_with_the_branch_environment() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let log = dir.path().parent().unwrap().join("hooks-branch.log");
        let _ = std::fs::remove_file(&log);
        let mut opts = opts_yes_skip_network();
        opts.hooks.before_delete_branch = Some(logging_hook("before", &log));
        opts.hooks.after_delete_branch = Some(logging_hook("after", &log));

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!git.branch_exists("feature/done")?);
        let logged = std::fs::read_to_string(&log)?;
        let _ = std::fs::remove_file(&log);
        assert_eq!(logged, "before||feature/done\nafter||feature/done\n");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_before_branch_hook_keeps_the_branch() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let mut opts = opts_yes_skip_network();
        opts.hooks.before_delete_branch = Some("exit 1".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 1);
        assert!(git.branch_exists("feature/done")?);
        assert_eq!(report.local.branches[0].status, ItemStatus::Failed);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_after_branch_hook_warns_and_the_branch_still_counts_as_deleted() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let mut opts = opts_yes_skip_network();
        opts.hooks.after_delete_branch = Some("exit 1".to_string());

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0, "{:?}", report.errors);
        assert!(!git.branch_exists("feature/done")?);
        assert_eq!(report.local.branches[0].status, ItemStatus::Deleted);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("afterDeleteBranch"))
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_dry_run_never_runs_the_hooks() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;
        opts.hooks = Hooks {
            before_delete_worktree: Some("exit 1".to_string()),
            after_delete_worktree: Some("exit 1".to_string()),
            before_delete_branch: Some("exit 1".to_string()),
            after_delete_branch: Some("exit 1".to_string()),
        };

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.summary.errors, 0);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(Path::new(&wt_path).exists());
        assert!(git.branch_exists("feature/wt")?);
        Ok(())
    }

    // ── Report contents ──────────────────────────────────────────────

    /// Push a branch that is already merged into `main` to the local remote,
    /// so the remote-branch phase has something to delete.
    fn push_merged_branch(work_path: &std::path::Path, branch: &str) -> Result<()> {
        Command::new("git")
            .args(["checkout", "-b", branch])
            .current_dir(work_path)
            .output()?;
        Command::new("git")
            .args(["push", "-u", "origin", branch])
            .current_dir(work_path)
            .output()?;
        Command::new("git")
            .args(["checkout", "main"])
            .current_dir(work_path)
            .output()?;
        Ok(())
    }

    #[test]
    fn run_reports_deleted_local_branches() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;

        let report = run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        assert_eq!(report.version, Report::VERSION);
        assert!(!report.dry_run);
        assert_eq!(report.effort, Effort::Standard);
        assert!(report.fetch.skipped);
        assert!(report.pull.skipped);
        assert!(!report.local.skipped);
        assert_eq!(report.local.merged, vec!["feature/done".to_string()]);
        assert!(report.local.gone.is_empty());

        let branch = &report.local.branches[0];
        assert_eq!(branch.branch, "feature/done");
        assert_eq!(branch.reason, BranchReason::Merged);
        assert!(branch.selected);
        assert_eq!(branch.status, ItemStatus::Deleted);
        assert!(branch.worktree.is_none());

        assert_eq!(report.summary.local_branches_deleted, 1);
        assert_eq!(report.summary.errors, 0);
        assert!(report.errors.is_empty());
        Ok(())
    }

    #[test]
    fn run_reports_dry_run_candidates_without_deleting() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo_with_branches()?;
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(report.dry_run);
        assert_eq!(report.local.branches[0].status, ItemStatus::DryRun);
        assert_eq!(report.summary.local_branches_deleted, 0);
        Ok(())
    }

    #[test]
    fn run_reports_a_worktree_removal() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;

        let report = run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        let entry = report
            .local
            .worktrees
            .iter()
            .find(|wt| wt.path.ends_with("worktree-feature"))
            .expect("the branch worktree must be reported");
        assert_eq!(entry.branch.as_deref(), Some("feature/wt"));
        assert_eq!(entry.kind, WorktreeKind::Branch);
        assert_eq!(entry.status, ItemStatus::Removed);
        assert_eq!(report.summary.worktrees_removed, 1);

        let reported = report
            .local
            .branches
            .iter()
            .find(|b| b.branch == "feature/wt")
            .expect("the branch must be reported");
        assert!(
            reported.worktree.is_some(),
            "a branch with a worktree must expose its path"
        );
        Ok(())
    }

    #[test]
    fn run_reports_a_locked_worktree_as_skipped() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_locked_worktree()?;

        let report = run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        let entry = report
            .local
            .worktrees
            .iter()
            .find(|wt| wt.path.ends_with("worktree-locked"))
            .expect("the locked worktree must be reported");
        assert_eq!(entry.branch.as_deref(), Some("feature/locked-wt"));
        assert_eq!(entry.status, ItemStatus::Locked);
        assert_eq!(report.summary.worktrees_removed, 0);
        Ok(())
    }

    #[test]
    fn out_of_scope_worktrees_keep_their_stale_locks() -> Result<()> {
        for scope in ["disabled", "ignored", "protected", "young", "dirty"] {
            let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_stale_locked_worktree()?;
            // Git canonicalizes linked-worktree paths; macOS temporary roots
            // can use /var while Git reports the /private/var destination.
            // Canonicalize both sides since Windows adds a verbatim prefix
            // that Git's listing omits even when both identify the same path.
            let expected_path = std::fs::canonicalize(&wt_path)?;
            let mut config = default_config();
            let mut opts = opts_yes_skip_network();
            match scope {
                "disabled" => opts.no_worktrees = true,
                "ignored" => config.ignore.push("feature/stale-locked-wt".into()),
                "protected" => config.protected.push("feature/stale-locked-wt".into()),
                "young" => opts.min_age = "1d".parse()?,
                "dirty" => std::fs::write(Path::new(&wt_path).join("untracked.txt"), "keep")?,
                _ => unreachable!(),
            }
            run(&git, &config, &Ui::new(), &opts)?;
            let wt = git
                .worktree_list()?
                .into_iter()
                .find(|wt| std::fs::canonicalize(&wt.path).is_ok_and(|path| path == expected_path))
                .expect("worktree survives");
            assert!(wt.is_locked, "scope {scope} must not authorize unlocking");
        }
        Ok(())
    }

    #[test]
    fn run_unlocks_a_stale_lock_and_removes_the_worktree() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_stale_locked_worktree()?;

        let report = run(
            &git,
            &default_config(),
            &Ui::new(),
            &opts_yes_skip_network(),
        )?;

        assert!(
            !std::path::Path::new(&wt_path).exists(),
            "a stale lock must not prevent removal"
        );

        let branches = git.local_branches()?;
        assert!(
            !branches.contains(&"feature/stale-locked-wt".to_string()),
            "the branch should be deletable once its stale lock is cleared"
        );

        let entry = report
            .local
            .worktrees
            .iter()
            .find(|wt| wt.path.ends_with("worktree-stale-locked"))
            .expect("the worktree must be reported");
        assert_eq!(entry.status, ItemStatus::Removed);
        let stale_lock = entry
            .stale_lock
            .as_ref()
            .expect("a stale lock must be recorded on the entry");
        assert_eq!(stale_lock.pid, crate::test_helpers::DEAD_PID);
        assert_eq!(stale_lock.action, StaleLockAction::Unlocked);
        Ok(())
    }

    #[test]
    fn run_dry_run_never_unlocks_a_stale_lock() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_stale_locked_worktree()?;
        let mut opts = opts_yes_skip_network();
        opts.dry_run = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(
            std::path::Path::new(&wt_path).exists(),
            "--dry-run must not remove the worktree"
        );

        // The real git state must still be locked.
        let worktrees = git.worktree_list()?;
        assert!(
            worktrees
                .iter()
                .any(|wt| wt.path.ends_with("worktree-stale-locked") && wt.is_locked),
            "--dry-run must never actually unlock"
        );

        let entry = report
            .local
            .worktrees
            .iter()
            .find(|wt| wt.path.ends_with("worktree-stale-locked"))
            .expect("the worktree must be reported");
        let stale_lock = entry
            .stale_lock
            .as_ref()
            .expect("a stale lock must be recorded on the entry");
        assert_eq!(stale_lock.action, StaleLockAction::WouldUnlock);
        Ok(())
    }

    #[test]
    fn run_reports_a_failed_fetch() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo()?;
        Command::new("git")
            .args(["remote", "add", "broken", "/this/path/does/not/exist.git"])
            .current_dir(dir.path())
            .output()?;

        let config = Config {
            remotes: Some(vec!["broken".to_string()]),
            ..default_config()
        };
        let mut opts = opts_yes_skip_network();
        opts.no_fetch = false;
        opts.local_only = true;

        let report = run(&git, &config, &Ui::new(), &opts)?;

        assert!(!report.fetch.skipped);
        assert_eq!(report.fetch.remotes[0].name, "broken");
        assert_eq!(report.fetch.remotes[0].status, ItemStatus::Failed);
        assert_eq!(report.errors[0].action, "fetch from");
        assert_eq!(report.errors[0].target, "broken");
        assert_eq!(report.summary.errors, 1);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("Continuing without 1 remote(s)")),
            "the staleness warning must reach the report: {:?}",
            report.warnings
        );
        assert!(report.remotes_skipped, "--local-only must be reported");
        assert!(report.remotes.is_empty());
        Ok(())
    }

    #[test]
    fn run_reports_deleted_remote_branches() -> Result<()> {
        let (_dir, work_path, _bare_path) = crate::test_helpers::init_repo_with_local_remote()?;
        push_merged_branch(&work_path, "feature/remote-done")?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(report.local.skipped);
        assert!(!report.remotes_skipped);
        let remote = &report.remotes[0];
        assert_eq!(remote.remote, "origin");
        assert_eq!(remote.merged, vec!["feature/remote-done".to_string()]);
        assert_eq!(remote.branches[0].branch, "feature/remote-done");
        assert_eq!(remote.branches[0].status, ItemStatus::Deleted);
        assert_eq!(report.summary.remote_branches_deleted, 1);
        Ok(())
    }

    #[test]
    fn run_reports_remote_branches_left_alone_in_dry_run() -> Result<()> {
        let (_dir, work_path, _bare_path) = crate::test_helpers::init_repo_with_local_remote()?;
        push_merged_branch(&work_path, "feature/remote-dry")?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;
        opts.dry_run = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.remotes[0].branches[0].status, ItemStatus::DryRun);
        assert_eq!(report.summary.remote_branches_deleted, 0);
        assert!(
            git.merged_remote_branches("main", "origin")?
                .contains(&"feature/remote-dry".to_string()),
            "dry run must not delete the remote branch"
        );
        Ok(())
    }

    #[test]
    fn run_reports_a_remote_without_merged_branches() -> Result<()> {
        let (_dir, work_path, _bare_path) = crate::test_helpers::init_repo_with_local_remote()?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.remotes[0].remote, "origin");
        assert!(report.remotes[0].merged.is_empty());
        assert!(report.remotes[0].branches.is_empty());
        Ok(())
    }

    /// A strategy that cannot answer for a remote branch is reported as a
    /// warning instead of aborting the run.
    #[test]
    fn run_reports_remote_merge_detection_warnings() -> Result<()> {
        let (_dir, work_path, _bare_path) = crate::test_helpers::init_repo_with_local_remote()?;
        push_merged_branch(&work_path, "feature/remote-done")?;

        // A remote-tracking ref pointing at an object that does not exist:
        // every strategy probing it fails.
        let broken = work_path.join(".git/refs/remotes/origin/dangling");
        std::fs::create_dir_all(broken.parent().expect("a ref always has a parent"))?;
        std::fs::write(broken, "0000000000000000000000000000000000000001\n")?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(
            report.status,
            crate::report::Status::Success,
            "the run must not abort"
        );
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("Merge detection partially failed")),
            "the failure should surface as a warning, got {:?}",
            report.warnings
        );
        assert_eq!(
            report.remotes[0].merged,
            vec!["feature/remote-done".to_string()],
            "the other branches are still detected"
        );
        Ok(())
    }

    #[test]
    fn run_reports_a_failed_remote_branch_deletion() -> Result<()> {
        let (_dir, work_path, _bare_path) = crate::test_helpers::init_repo_with_local_remote()?;
        push_merged_branch(&work_path, "feature/remote-fail")?;

        // Detection reads remote-tracking refs, which stay valid; only the
        // deletion (a push) reaches the remote, and now cannot find it.
        Command::new("git")
            .args([
                "remote",
                "set-url",
                "origin",
                "/this/path/does/not/exist.git",
            ])
            .current_dir(&work_path)
            .output()?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.remote_only = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert_eq!(report.remotes[0].branches[0].status, ItemStatus::Failed);
        assert_eq!(report.summary.remote_branches_deleted, 0);
        assert_eq!(report.errors[0].action, "delete");
        assert_eq!(report.errors[0].target, "origin/feature/remote-fail");
        assert_eq!(report.summary.errors, 1);
        Ok(())
    }

    #[test]
    fn run_reports_a_failed_pull() -> Result<()> {
        let (dir, work_path, bare_path) = crate::test_helpers::init_repo_with_local_remote()?;

        // Diverge: the remote gains a commit while `main` gains a different
        // one locally, so the fast-forward-only pull must fail.
        crate::test_helpers::advance_remote(&bare_path, dir.path())?;
        std::fs::write(work_path.join("local.txt"), "local")?;
        Command::new("git")
            .args(["add", "."])
            .current_dir(&work_path)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "local divergence"])
            .current_dir(&work_path)
            .output()?;

        let git = Git::with_workdir(false, &work_path);
        let mut opts = opts_yes_skip_network();
        opts.no_pull = false;
        opts.local_only = true;

        let report = run(&git, &default_config(), &Ui::new(), &opts)?;

        assert!(!report.pull.skipped);
        let pulled = &report.pull.branches[0];
        assert_eq!(pulled.branch, "main");
        assert_eq!(pulled.remote, "origin");
        assert_eq!(pulled.status, ItemStatus::Failed);
        assert_eq!(report.errors[0].action, "pull");
        assert_eq!(report.errors[0].target, "main");
        Ok(())
    }
}
