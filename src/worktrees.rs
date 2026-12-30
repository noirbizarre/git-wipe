//! Discovery of linked worktrees, including orphans.
//!
//! An orphan is a worktree whose branch no longer exists locally — the residue
//! of a branch deleted without removing its worktree first.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;

use crate::branches::Filter;
use crate::duration::MinAge;
use crate::git::{Git, Worktree};

/// Find worktrees whose branch no longer exists locally.
///
/// Worktrees holding an ignored or protected branch are skipped: the recorded
/// branch name retains its protection even if its ref has disappeared.
pub fn find_orphan_worktrees(git: &Git, filter: &Filter) -> Result<Vec<Worktree>> {
    let worktrees = git.worktree_list()?;
    let local_branches = git.local_branches()?;

    let orphans: Vec<Worktree> = worktrees
        .into_iter()
        .filter(|wt| {
            // The main worktree looks orphaned while its branch has no commit yet, but
            // removing it would remove the repository.
            if wt.is_bare || wt.is_main {
                return false;
            }
            match &wt.branch {
                Some(branch) => !filter.is_excluded(branch) && !local_branches.contains(branch),
                // Detached HEAD worktrees are not considered orphans
                None => false,
            }
        })
        .collect();

    Ok(orphans)
}

/// Find worktrees whose branch is in the list of branches about to be deleted.
#[cfg(test)]
fn find_branch_worktrees(git: &Git, branches: &[String]) -> Result<Vec<Worktree>> {
    let worktrees = git.worktree_list()?;

    let matching: Vec<Worktree> = worktrees
        .into_iter()
        .filter(|wt| {
            if wt.is_bare {
                return false;
            }
            match &wt.branch {
                Some(branch) => branches.contains(branch),
                None => false,
            }
        })
        .collect();

    Ok(matching)
}

/// How long ago a worktree was last meaningfully changed.
///
/// Age is the most recent of:
/// - the newest mtime among tracked and untracked-but-not-ignored files
///   (`git ls-files --cached --others --exclude-standard`), and
/// - the committer date of `HEAD`.
///
/// Gitignored churn — `target/`, `node_modules/`, build output, caches — is
/// excluded from the mtime scan, so a build or a dependency install cannot
/// make a months-stale worktree look fresh. A freshly checked-out file's
/// mtime is set to checkout time, so a worktree just created from a stale
/// default branch still reads as fresh even though `HEAD`'s committer date
/// is old — the very case `--min-age` exists to protect.
///
/// Falls back to the birth (or modification) time of the worktree's
/// administrative directory — the previous metric — when the tree cannot be
/// enumerated: an orphan whose checkout was removed, a corrupted index, or
/// another broken worktree.
///
/// Returns `None` when the age cannot be established at all (unreadable
/// metadata, or a filesystem without birth *or* modification times).
/// Callers must treat that as "old enough": the guard is a safety net, not a
/// reason to refuse work.
///
/// A reference that is at or after `SystemTime::now()` — plausible on a
/// virtualized CI clock (an NTP step, VM clock jitter) for a worktree
/// created moments ago — is *not* treated as unknown: it resolves to
/// [`Duration::ZERO`] instead, since the most plausible explanation is that
/// the change really did just happen. Falling back to "unknown" (and thus
/// "old enough") here would defeat the very purpose of a freshness guard.
pub fn worktree_age(git: &Git, wt: &Worktree) -> Option<Duration> {
    let reference = last_real_change(git, &wt.path).or_else(|| admin_dir_time(git, wt))?;
    Some(
        SystemTime::now()
            .duration_since(reference)
            .unwrap_or(Duration::ZERO),
    )
}

/// The newest of the tracked/untracked file mtimes and `HEAD`'s committer
/// date, or `None` when the worktree's tree cannot be enumerated.
fn last_real_change(git: &Git, path: &Path) -> Option<SystemTime> {
    let files = git.worktree_files(path).ok()?;
    let newest_file = files
        .iter()
        // Checkout freshness belongs to the link, not an unrelated external target.
        .filter_map(|f| fs::symlink_metadata(path.join(f)).ok()?.modified().ok())
        .max();

    let head_date = git
        .committer_date(path, "HEAD")
        .ok()
        .flatten()
        .map(|secs| UNIX_EPOCH + Duration::from_secs(secs));

    match (newest_file, head_date) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

/// The previous metric: birth (or modification) time of the worktree's
/// administrative directory. Used only as a fallback now.
fn admin_dir_time(git: &Git, wt: &Worktree) -> Option<SystemTime> {
    let admin_dir = git.worktree_git_dir(&wt.path).ok()?;
    let metadata = fs::metadata(&admin_dir).ok()?;
    metadata.created().or_else(|_| metadata.modified()).ok()
}

/// Whether `wt` last changed less than `min_age` ago and must be left alone.
///
/// A zero `min_age` short-circuits, so the default configuration costs no
/// extra `git` invocation.
pub fn is_too_young(git: &Git, wt: &Worktree, min_age: MinAge) -> bool {
    if min_age.is_zero() {
        return false;
    }
    worktree_age(git, wt).is_some_and(|age| age < min_age.as_duration())
}

/// The on-disk size of `wt`'s working tree, in bytes.
///
/// A hand-rolled recursive walk rather than a `du` shell-out: portable, and
/// avoids a process spawn per worktree. Symlinks are counted by their own
/// (small) metadata rather than followed — safe against cycles, and avoids
/// double-counting a target that lives elsewhere. Entries that cannot be read
/// (a permission error, a race with concurrent mutation) are skipped rather
/// than failing the whole walk: a partial answer beats none for what is
/// inherently an approximation.
///
/// Returns `None` only when the worktree's own root cannot be read at all
/// (e.g. it was already removed).
pub fn worktree_size(wt: &Worktree) -> Option<u64> {
    if !wt.path.is_dir() {
        return None;
    }
    dir_size(&wt.path)
}

/// Recursively sum file sizes under `path`. Failure to enumerate this root is
/// unknown; unreadable descendants contribute zero to a best-effort total.
fn dir_size(path: &Path) -> Option<u64> {
    let entries = fs::read_dir(path).ok()?;
    Some(
        entries
            .filter_map(Result::ok)
            .map(|entry| match entry.metadata() {
                // `DirEntry::metadata` does not follow symlinks, unlike
                // `fs::metadata`, so a symlink is measured as itself.
                // Only the top-level failure makes the whole estimate unknown.
                Ok(meta) if meta.is_dir() => dir_size(&entry.path()).unwrap_or(0),
                Ok(meta) => meta.len(),
                Err(_) => 0,
            })
            .sum(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::process::Command;

    #[cfg(unix)]
    #[test]
    fn unreadable_roots_have_unknown_size_but_unreadable_descendants_keep_partial_totals()
    -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;
        let hidden = wt.path.join("unreadable");
        fs::create_dir(&hidden)?;
        fs::write(hidden.join("payload"), vec![0; 4096])?;
        let full = worktree_size(&wt).expect("readable root");
        let permissions = fs::metadata(&hidden)?.permissions();
        fs::set_permissions(&hidden, fs::Permissions::from_mode(0o000))?;
        let denied = fs::read_dir(&hidden).is_err();
        let partial = worktree_size(&wt);
        // Restore before assertions or skipping so fixture cleanup always works.
        fs::set_permissions(&hidden, permissions)?;
        if !denied {
            eprintln!(
                "skipping permission assertions: this user can enumerate mode-000 directories"
            );
            return Ok(());
        }
        assert_eq!(partial, Some(full - 4096));

        let permissions = fs::metadata(&wt.path)?.permissions();
        fs::set_permissions(&wt.path, fs::Permissions::from_mode(0o000))?;
        let denied = fs::read_dir(&wt.path).is_err();
        let size = worktree_size(&wt);
        fs::set_permissions(&wt.path, permissions)?;
        assert!(denied, "fixture root must actually be unreadable");
        assert_eq!(size, None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn fresh_symlink_only_worktrees_stay_young_regardless_of_their_targets() -> Result<()> {
        for dangling in [false, true] {
            let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
            let wt = worktree(&git)?;
            let wt_dir = Path::new(&wt_path);
            backdate_head(wt_dir, 2 * 24 * 3600)?;
            // No ordinary checkout file may mask a lost symlink mtime.
            fs::remove_file(wt_dir.join("README.md"))?;
            let external = tempfile::tempdir()?;
            let target = external.path().join("target");
            if !dangling {
                fs::write(&target, "old external content")?;
                backdate_file(&target, 2 * 24 * 3600)?;
            }
            std::os::unix::fs::symlink(&target, wt_dir.join("link"))?;

            assert!(
                is_too_young(&git, &wt, "1d".parse()?),
                "dangling={dangling}"
            );
            let before = last_real_change(&git, wt_dir).expect("checkout age");
            // A future target mtime makes accidental target-following deterministic.
            fs::write(&target, "changed external content")?;
            fs::File::options()
                .write(true)
                .open(&target)?
                .set_modified(SystemTime::now() + Duration::from_secs(3600))?;
            assert_eq!(last_real_change(&git, wt_dir), Some(before));
        }
        Ok(())
    }

    #[test]
    fn recently_changed_quoted_files_keep_an_old_commit_worktree_young() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo()?;
        // Leave no ordinary file whose mtime could mask a lost quoted path.
        for entry in fs::read_dir(dir.path())? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::remove_file(entry.path())?;
            }
        }
        let status = Command::new("git")
            .args(["commit", "--allow-empty", "--amend", "--no-edit"])
            .env("GIT_COMMITTER_DATE", "2000-01-01T00:00:00Z")
            .current_dir(dir.path())
            .status()?;
        assert!(status.success());
        fs::write(dir.path().join("é recent file"), "new content")?;
        let wt = git.worktree_list()?.remove(0);
        assert!(is_too_young(&git, &wt, "1d".parse()?));
        Ok(())
    }

    #[test]
    fn find_branch_worktrees_matches_linked_worktrees() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;

        let worktrees = find_branch_worktrees(&git, &["feature/wt".to_string()])?;
        assert_eq!(worktrees.len(), 1);
        assert_eq!(worktrees[0].branch.as_deref(), Some("feature/wt"));
        Ok(())
    }

    #[test]
    fn find_branch_worktrees_returns_nothing_without_a_match() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;

        let worktrees = find_branch_worktrees(&git, &["nonexistent".to_string()])?;
        assert!(worktrees.is_empty());
        Ok(())
    }

    #[test]
    fn find_orphan_worktrees_none_initially() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;

        // All worktrees have existing branches, so no orphans
        let orphans = find_orphan_worktrees(&git, &Filter::load(&git, &Config::default())?)?;
        assert!(orphans.is_empty());
        Ok(())
    }

    #[test]
    fn find_orphan_worktrees_detects_orphan() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let path = _dir.path();

        // Use update-ref to delete the branch ref directly, bypassing the
        // check that prevents deleting a branch checked out in a worktree.
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/wt"])
            .current_dir(path)
            .output()?;

        // Now the worktree's branch no longer exists, so it's orphaned
        let orphans = find_orphan_worktrees(&git, &Filter::load(&git, &Config::default())?)?;
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].branch.as_deref(), Some("feature/wt"));
        Ok(())
    }

    #[test]
    fn worktree_age_of_a_fresh_worktree_is_small() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;

        let age = worktree_age(&git, &wt).expect("age should be resolvable");
        assert!(age < Duration::from_secs(60), "unexpected age: {age:?}");
        Ok(())
    }

    #[test]
    fn worktree_age_treats_a_future_reference_as_zero() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;
        let wt_dir = std::path::Path::new(&wt_path);

        // Simulate clock skew (e.g. an NTP step on a virtualized CI runner)
        // making the freshest reference appear to be after "now": push a
        // tracked file's mtime an hour into the future.
        let file = std::fs::File::options()
            .write(true)
            .open(wt_dir.join("README.md"))?;
        file.set_modified(SystemTime::now() + Duration::from_secs(3600))?;

        assert_eq!(
            worktree_age(&git, &wt),
            Some(Duration::ZERO),
            "a reference newer than 'now' must resolve to zero, not unknown"
        );
        Ok(())
    }

    #[test]
    fn fresh_worktree_is_too_young() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;

        assert!(is_too_young(&git, &wt, "1h".parse()?));
        Ok(())
    }

    #[test]
    fn zero_min_age_never_reports_a_worktree_as_young() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;

        assert!(!is_too_young(&git, &wt, MinAge::default()));
        Ok(())
    }

    #[test]
    fn worktree_size_is_positive_for_a_populated_worktree() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;

        let size = worktree_size(&wt).expect("size should be resolvable");
        assert!(size > 0, "a checked-out worktree must have some size");
        Ok(())
    }

    #[test]
    fn worktree_size_grows_when_a_file_is_added() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;
        let wt_dir = std::path::Path::new(&wt_path);

        let before = worktree_size(&wt).expect("size should be resolvable");
        std::fs::write(wt_dir.join("padding.bin"), vec![0u8; 4096])?;
        let after = worktree_size(&wt).expect("size should be resolvable");

        assert!(
            after >= before + 4096,
            "expected size to grow by at least the new file's bytes: {before} -> {after}"
        );
        Ok(())
    }

    #[test]
    fn worktree_size_returns_none_for_a_missing_worktree() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let mut wt = worktree(&git)?;
        wt.path = std::path::PathBuf::from("/this/path/does/not/exist");

        assert!(worktree_size(&wt).is_none());
        Ok(())
    }

    #[test]
    fn gitignored_churn_does_not_refresh_an_old_worktrees_age() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;
        let wt_dir = std::path::Path::new(&wt_path);

        // Track a .gitignore so a later gitignored file is genuinely
        // excluded, then push both tracked files' mtimes and HEAD's
        // committer date into the past.
        std::fs::write(wt_dir.join(".gitignore"), "target/\n")?;
        Command::new("git")
            .args(["add", ".gitignore"])
            .current_dir(wt_dir)
            .output()?;
        Command::new("git")
            .args(["commit", "-m", "add gitignore"])
            .current_dir(wt_dir)
            .output()?;

        const TWO_DAYS: u64 = 2 * 24 * 3600;
        for name in ["README.md", ".gitignore"] {
            backdate_file(&wt_dir.join(name), TWO_DAYS)?;
        }
        backdate_head(wt_dir, TWO_DAYS)?;

        let baseline = worktree_age(&git, &wt).expect("age should resolve");
        assert!(
            baseline > Duration::from_secs(23 * 3600),
            "backdating did not take effect: {baseline:?}"
        );

        // Touch only a gitignored file.
        std::fs::create_dir_all(wt_dir.join("target"))?;
        std::fs::write(wt_dir.join("target/build.log"), "noise")?;

        let age = worktree_age(&git, &wt).expect("age should resolve");
        assert!(
            age > Duration::from_secs(23 * 3600),
            "gitignored churn made an old worktree look fresh: {age:?}"
        );
        Ok(())
    }

    #[test]
    fn an_ancient_head_does_not_make_a_freshly_checked_out_worktree_look_old() -> Result<()> {
        let (_dir, git, wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;
        let wt_dir = std::path::Path::new(&wt_path);

        // Files were just checked out, so their mtimes are fresh; only
        // backdate HEAD's committer date.
        backdate_head(wt_dir, 2 * 24 * 3600)?;

        let age = worktree_age(&git, &wt).expect("age should resolve");
        assert!(
            age < Duration::from_secs(60),
            "an ancient HEAD made a fresh worktree look old: {age:?}"
        );
        Ok(())
    }

    #[test]
    fn worktree_age_resolves_for_an_orphaned_worktree() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let path = _dir.path();

        // Delete the branch ref directly, bypassing the check that prevents
        // deleting a branch checked out in a worktree.
        Command::new("git")
            .args(["update-ref", "-d", "refs/heads/feature/wt"])
            .current_dir(path)
            .output()?;

        let orphans = find_orphan_worktrees(&git, &Filter::load(&git, &Config::default())?)?;
        let wt = orphans.into_iter().next().expect("orphan worktree");

        let age = worktree_age(&git, &wt);
        assert!(
            age.is_some(),
            "age should still resolve when the tree is intact but the branch is gone"
        );
        Ok(())
    }

    #[test]
    fn worktree_age_falls_back_to_the_admin_dir_when_the_index_is_unreadable() -> Result<()> {
        let (_dir, git, _wt_path) = crate::test_helpers::init_repo_with_worktree()?;
        let wt = worktree(&git)?;

        // Corrupt the worktree's own index so `git ls-files` fails, forcing
        // the fallback to the admin-dir metric.
        let index_path = git.worktree_git_dir(&wt.path)?.join("index");
        std::fs::write(&index_path, b"not-an-index")?;

        let age = worktree_age(&git, &wt);
        assert!(
            age.is_some_and(|age| age < Duration::from_secs(60)),
            "should fall back to the freshly created admin dir: {age:?}"
        );
        Ok(())
    }

    /// The single linked worktree of the `init_repo_with_worktree` fixture.
    fn worktree(git: &Git) -> Result<Worktree> {
        let worktrees = find_branch_worktrees(git, &["feature/wt".to_string()])?;
        Ok(worktrees.into_iter().next().expect("fixture worktree"))
    }

    /// Push a file's mtime `secs_ago` into the past.
    fn backdate_file(path: &std::path::Path, secs_ago: u64) -> Result<()> {
        let file = std::fs::File::options().write(true).open(path)?;
        file.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))?;
        Ok(())
    }

    /// Amend the commit at `HEAD` in `repo` so its committer date is
    /// `secs_ago` in the past, without touching the working tree (the tree
    /// content is unchanged, so `git commit --amend` does not rewrite files).
    fn backdate_head(repo: &std::path::Path, secs_ago: u64) -> Result<()> {
        let epoch = (SystemTime::now() - Duration::from_secs(secs_ago))
            .duration_since(UNIX_EPOCH)?
            .as_secs();
        Command::new("git")
            .args([
                "commit",
                "--amend",
                "--no-edit",
                "--date",
                &format!("@{epoch}"),
            ])
            .env("GIT_COMMITTER_DATE", format!("@{epoch}"))
            .current_dir(repo)
            .output()?;
        Ok(())
    }
}
