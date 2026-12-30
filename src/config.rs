//! The `[wipe]` git config section, and the first-run setup wizard.
//!
//! Configuration is read from any git config scope. Setup and default edits
//! write to the repository-local `.git/config`; explicit global edits target
//! user-wide settings. [`Config::try_load`] returns `None` when the section is
//! absent. That, or a configuration protecting no branch, triggers the wizard in
//! [`load_or_setup`].

use anyhow::{Context, Result};

use crate::branches::Effort;
use crate::duration::MinAge;
use crate::forge::{self, ForgeSetting};
use crate::git::Git;
use crate::message::Message;
use crate::size::Size;
use crate::ui::Ui;

/// The git config section name used for all git-wipe settings.
pub const SECTION: &str = "wipe";

/// The question the wizard asks before replacing the deprecated `wipe.worktrunk`.
pub const WORKTRUNK_MIGRATION_PROMPT: &str = "wipe.worktrunk is deprecated: replace it with a wipe.deleteWorktree command that runs `wt remove`?";

/// Split a comma-separated prompt answer into trimmed, non-empty patterns.
fn parse_patterns(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse a `wipe.jobs` value.
///
/// Zero is rejected rather than silently promoted to one: it is far more likely
/// to be a mistake than a request, and `--jobs 0` is refused by clap for the
/// same reason.
fn parse_jobs(input: &str) -> Result<u32> {
    let jobs: u32 = input.trim().parse().map_err(|err| {
        Message::default()
            .value(input)
            .text(" is not a number")
            .context(anyhow::Error::new(err))
    })?;
    if jobs == 0 {
        anyhow::bail!("must be at least 1");
    }
    Ok(jobs)
}

/// Parse a configuration value with git's own boolean spellings.
fn parse_bool(input: &str) -> Result<bool> {
    crate::git::parse_git_bool(input).ok_or_else(|| {
        Message::default()
            .value(input)
            .text(" is not a boolean (use true/false, yes/no, on/off or 1/0)")
            .into()
    })
}

/// Check that `value` is acceptable for the `[wipe]` key `key`, using the same
/// parsers as [`Config::try_load`].
///
/// `config set` runs this before writing, so a bad value is refused up front
/// instead of making every later command fail with "invalid wipe.<key>".
/// Unknown keys are refused too: they would be written and then ignored.
pub fn validate_value(key: &str, value: &str) -> Result<()> {
    match key.to_ascii_lowercase().as_str() {
        "protected" | "ignore" => {
            // Compile with the runtime filter's parser so accepted writes remain consumable.
            crate::branches::build_matcher(&[value.to_string()]).context(
                "invalid branch glob; correct unmatched brackets, braces or escapes before saving",
            )?;
        }
        "remote" => {}
        "deleteworktree" | "deletebranch" => {
            // An empty command would "succeed" without deleting anything.
            anyhow::ensure!(
                !value.trim().is_empty(),
                "use a shell command; unset the key to use Git's own deletion"
            );
        }
        "beforedeleteworktree"
        | "afterdeleteworktree"
        | "beforedeletebranch"
        | "afterdeletebranch" => {
            // An empty hook would silently do nothing, which hides a typo.
            anyhow::ensure!(
                !value.trim().is_empty(),
                "use a shell command; unset the key to run no hook"
            );
        }
        "forgerepo" => {
            anyhow::ensure!(
                !value.trim().is_empty() && !value.chars().any(char::is_whitespace),
                "use a non-empty remote name or repository URL without whitespace"
            );
            if value.contains(':') {
                anyhow::ensure!(
                    forge::RemoteUrl::parse(value).is_some(),
                    "use a remote name or a forge repository URL"
                );
            }
        }
        "worktrunk" | "noremote" | "ignorelocks" | "checkbusy" => {
            parse_bool(value)?;
        }
        "effort" => {
            value.parse::<Effort>()?;
        }
        "minage" => {
            value.parse::<MinAge>()?;
        }
        "minsize" => {
            value.parse::<Size>()?;
        }
        "jobs" => {
            parse_jobs(value)?;
        }
        "forge" => {
            value.parse::<ForgeSetting>()?;
        }
        _ => {
            return Err(Message::new("unknown key ")
                .value(key)
                .text(
                    ", expected one of: protected, ignore, remote, deleteWorktree, \
             deleteBranch, beforeDeleteWorktree, afterDeleteWorktree, beforeDeleteBranch, \
             afterDeleteBranch, worktrunk (deprecated), noRemote, ignoreLocks, checkBusy, effort, minAge, \
             minSize, jobs, forge, forgeRepo",
                )
                .into());
        }
    }
    Ok(())
}

/// Limit the generic interface to settings actually consumed by git-wipe.
pub fn normalize_key(key: &str) -> Result<String> {
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("branch.") {
        if let Some((prefix, suffix)) = key.rsplit_once('.')
            && prefix.len() > "branch.".len()
            && matches!(
                suffix.to_ascii_lowercase().as_str(),
                "wipe-protected" | "wipe-ignored"
            )
        {
            // Git subsection names are case-sensitive, unlike section and variable names.
            return Ok(format!(
                "branch.{}.{}",
                &prefix[7..],
                suffix.to_ascii_lowercase()
            ));
        }
        return Err(Message::new("unknown branch key ")
            .value(key)
            .text("; use branch.<name>.wipe-protected or branch.<name>.wipe-ignored")
            .into());
    }
    let short = lower.strip_prefix("wipe.").unwrap_or(&lower);
    anyhow::ensure!(
        matches!(
            short,
            "protected"
                | "ignore"
                | "remote"
                | "forgerepo"
                | "deleteworktree"
                | "deletebranch"
                | "beforedeleteworktree"
                | "afterdeleteworktree"
                | "beforedeletebranch"
                | "afterdeletebranch"
                | "worktrunk"
                | "noremote"
                | "ignorelocks"
                | "checkbusy"
                | "effort"
                | "minage"
                | "minsize"
                | "jobs"
                | "forge"
        ),
        Message::new("unknown configuration key ")
            .value(key)
            .text("; see `git wipe config set --help`")
    );
    Ok(format!("wipe.{short}"))
}

/// Validate and canonicalize accepted booleans before Git persists literal text.
pub fn normalize_value(full_key: &str, value: &str) -> Result<String> {
    if let Some(key) = full_key.strip_prefix("wipe.") {
        validate_value(key, value)?;
        match key {
            // Git's typed reader rejects padded literal booleans accepted by our parser.
            "worktrunk" | "noremote" | "ignorelocks" | "checkbusy" => {
                Ok(parse_bool(value)?.to_string())
            }
            "forge" => Ok(value.parse::<ForgeSetting>()?.to_string()),
            _ => Ok(value.to_owned()),
        }
    } else {
        // Branch flags must round-trip through the same typed Git reader as wipe flags.
        Ok(parse_bool(value)?.to_string())
    }
}

/// Stored configuration from the `[wipe]` git config section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Glob patterns for branches that should never be deleted.
    pub protected: Vec<String>,
    /// Glob patterns for branches git-wipe should ignore entirely: they are not
    /// fetched, never become merge targets, and never appear as candidates.
    pub ignore: Vec<String>,
    /// Remotes to consider for remote branch deletion.
    /// `None` means *all* remotes.
    pub remotes: Option<Vec<String>>,
    /// Disable remote deletion without changing fetch selection.
    /// Explicit false can override an inherited global true.
    pub no_remote: Option<bool>,
    /// `None` enables the built-in dependency lock-file exclusions.
    pub ignore_locks: Option<bool>,
    /// None enables process-cwd protection by default.
    pub check_busy: Option<bool>,
    /// Deprecated `wipe.worktrunk`: `true` is read as the
    /// [`crate::user_command::WORKTRUNK_RECIPE`] command and any value prints a
    /// warning. It is ignored when `delete_worktree` is set.
    pub worktrunk: Option<bool>,
    /// Shell command that removes a worktree instead of `git worktree remove`.
    /// `None` uses Git.
    pub delete_worktree: Option<String>,
    /// Shell command that deletes a local branch instead of Git's checked deletion.
    /// `None` uses Git.
    pub delete_branch: Option<String>,
    /// Shell command that runs before a worktree is removed. `None` runs nothing.
    pub before_delete_worktree: Option<String>,
    /// Shell command that runs after a worktree is removed. `None` runs nothing.
    pub after_delete_worktree: Option<String>,
    /// Shell command that runs before a local branch is deleted. `None` runs nothing.
    pub before_delete_branch: Option<String>,
    /// Shell command that runs after a local branch is deleted. `None` runs nothing.
    pub after_delete_branch: Option<String>,
    /// How thorough merge detection should be.
    /// `None` means use [`Effort::default`].
    pub effort: Option<Effort>,
    /// Minimum age a worktree must have before it may be removed.
    /// `None` means use [`MinAge::default`], i.e. no guard.
    pub min_age: Option<MinAge>,
    /// Minimum on-disk size a worktree must have before it may be removed.
    /// `None` means use [`Size::default`], i.e. no guard.
    pub min_size: Option<Size>,
    /// How many read-only git probes may run at once during analysis.
    /// `None` means use the CPU count.
    pub jobs: Option<u32>,
    /// Whether to ask the forge about merged or closed pull/merge requests first.
    /// `None` means off.
    pub forge: Option<ForgeSetting>,
    /// Explicit destination repositories; absent means infer from protection.
    pub forge_repos: Option<Vec<String>>,
}

/// A conventional starting point: `main` and `master` protected.
///
/// A wipe run never reaches this: [`load_configured`] returning `None` runs the
/// setup wizard, whose own fallback is `main` alone. The one runtime user is
/// `git wipe status` in an unconfigured repository, which falls back to this
/// rather than prompting; tests use it too.
impl Default for Config {
    fn default() -> Self {
        Self {
            protected: vec!["main".to_string(), "master".to_string()],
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
}

impl Config {
    /// Whether any branch is protected, by pattern or by `branch.<name>.wipe-protected`.
    pub fn has_protection(&self, git: &Git) -> Result<bool> {
        Ok(!self.protected.is_empty() || !git.branch_protected_list()?.is_empty())
    }

    /// Load configuration from the `[wipe]` git config section.
    ///
    /// Returns `Ok(None)` if the section doesn't exist (first-run scenario),
    /// which is why this is `try_load` rather than `load`: absence is an
    /// expected outcome, distinct from a failure to read the config.
    pub fn try_load(git: &Git) -> Result<Option<Self>> {
        Self::try_load_scoped(git, crate::git::ConfigReadScope::Effective)
    }

    /// Global summaries must not inherit repository-local settings.
    pub fn try_load_scoped(git: &Git, scope: crate::git::ConfigReadScope) -> Result<Option<Self>> {
        if !git.config_section_exists_scoped(SECTION, scope)? {
            return Ok(None);
        }

        let protected = git.config_get_all_scoped(&format!("{SECTION}.protected"), scope)?;
        let ignore = git.config_get_all_scoped(&format!("{SECTION}.ignore"), scope)?;

        let remotes = {
            let vals = git.config_get_all_scoped(&format!("{SECTION}.remote"), scope)?;
            if vals.is_empty() { None } else { Some(vals) }
        };

        let no_remote = git
            .config_get_bool_scoped(&format!("{SECTION}.noremote"), scope)
            .with_context(|| format!("invalid {SECTION}.noremote in git config"))?;

        let ignore_locks = git
            .config_get_bool_scoped(&format!("{SECTION}.ignorelocks"), scope)
            .with_context(|| format!("invalid {SECTION}.ignorelocks in git config"))?;

        let check_busy = git
            .config_get_bool_scoped(&format!("{SECTION}.checkbusy"), scope)
            .with_context(|| format!("invalid {SECTION}.checkbusy in git config"))?;

        let worktrunk = git
            .config_get_bool_scoped(&format!("{SECTION}.worktrunk"), scope)
            .with_context(|| format!("invalid {SECTION}.worktrunk in git config"))?;

        let delete_worktree = git.config_get_scoped(&format!("{SECTION}.deleteworktree"), scope)?;
        let delete_branch = git.config_get_scoped(&format!("{SECTION}.deletebranch"), scope)?;
        let before_delete_worktree =
            git.config_get_scoped(&format!("{SECTION}.beforedeleteworktree"), scope)?;
        let after_delete_worktree =
            git.config_get_scoped(&format!("{SECTION}.afterdeleteworktree"), scope)?;
        let before_delete_branch =
            git.config_get_scoped(&format!("{SECTION}.beforedeletebranch"), scope)?;
        let after_delete_branch =
            git.config_get_scoped(&format!("{SECTION}.afterdeletebranch"), scope)?;
        for (key, value) in [
            ("deleteWorktree", &delete_worktree),
            ("deleteBranch", &delete_branch),
            ("beforeDeleteWorktree", &before_delete_worktree),
            ("afterDeleteWorktree", &after_delete_worktree),
            ("beforeDeleteBranch", &before_delete_branch),
            ("afterDeleteBranch", &after_delete_branch),
        ] {
            if let Some(value) = value {
                validate_value(&key.to_ascii_lowercase(), value)
                    .with_context(|| format!("invalid {SECTION}.{key} in git config"))?;
            }
        }

        let effort = git
            .config_get_scoped(&format!("{SECTION}.effort"), scope)?
            .map(|v| v.parse::<Effort>())
            .transpose()
            .with_context(|| format!("invalid {SECTION}.effort in git config"))?;

        let min_age = git
            .config_get_scoped(&format!("{SECTION}.minage"), scope)?
            .map(|v| v.parse::<MinAge>())
            .transpose()
            .with_context(|| format!("invalid {SECTION}.minage in git config"))?;

        let min_size = git
            .config_get_scoped(&format!("{SECTION}.minsize"), scope)?
            .map(|v| v.parse::<Size>())
            .transpose()
            .with_context(|| format!("invalid {SECTION}.minsize in git config"))?;

        let jobs = git
            .config_get_scoped(&format!("{SECTION}.jobs"), scope)?
            .map(|v| parse_jobs(&v))
            .transpose()
            .with_context(|| format!("invalid {SECTION}.jobs in git config"))?;

        let forge = git
            .config_get_scoped(&format!("{SECTION}.forge"), scope)?
            .map(|v| v.parse::<ForgeSetting>())
            .transpose()
            .with_context(|| format!("invalid {SECTION}.forge in git config"))?;

        let forge_repos = git.config_get_all_scoped(&format!("{SECTION}.forgerepo"), scope)?;
        let forge_repos = (!forge_repos.is_empty()).then_some(forge_repos);

        Ok(Some(Self {
            protected,
            ignore,
            remotes,
            no_remote,
            ignore_locks,
            check_busy,
            worktrunk,
            delete_worktree,
            delete_branch,
            before_delete_worktree,
            after_delete_worktree,
            before_delete_branch,
            after_delete_branch,
            effort,
            min_age,
            min_size,
            jobs,
            forge,
            forge_repos,
        }))
    }

    /// Persist configuration to the `[wipe]` git config section.
    #[cfg(test)]
    pub fn save(&self, git: &Git) -> Result<()> {
        match self.check_busy {
            Some(value) => git.config_set(
                &format!("{SECTION}.checkbusy"),
                if value { "true" } else { "false" },
            )?,
            None => git.config_unset_all(&format!("{SECTION}.checkbusy"))?,
        }
        git.config_unset_all(&format!("{SECTION}.forgerepo"))?;
        if let Some(repositories) = &self.forge_repos {
            for repository in repositories {
                git.config_add(&format!("{SECTION}.forgerepo"), repository)?;
            }
        }
        // Protected branches (multi-value)
        git.config_unset_all(&format!("{SECTION}.protected"))?;
        for pattern in &self.protected {
            git.config_add(&format!("{SECTION}.protected"), pattern)?;
        }

        // Ignored branch patterns (multi-value)
        git.config_unset_all(&format!("{SECTION}.ignore"))?;
        for pattern in &self.ignore {
            git.config_add(&format!("{SECTION}.ignore"), pattern)?;
        }

        // Remotes (multi-value, optional)
        git.config_unset_all(&format!("{SECTION}.remote"))?;
        if let Some(ref remotes) = self.remotes {
            for remote in remotes {
                git.config_add(&format!("{SECTION}.remote"), remote)?;
            }
        }

        // Persist false as well: unsetting it would expose a global disable again.
        match self.no_remote {
            Some(value) => git.config_set(
                &format!("{SECTION}.noremote"),
                if value { "true" } else { "false" },
            )?,
            None => git.config_unset_all(&format!("{SECTION}.noremote"))?,
        }

        // Explicit false must survive saving and setup reruns.
        match self.ignore_locks {
            Some(value) => git.config_set(
                &format!("{SECTION}.ignorelocks"),
                if value { "true" } else { "false" },
            )?,
            None => git.config_unset_all(&format!("{SECTION}.ignorelocks"))?,
        }

        for (key, value) in [
            ("deleteworktree", &self.delete_worktree),
            ("deletebranch", &self.delete_branch),
            ("beforedeleteworktree", &self.before_delete_worktree),
            ("afterdeleteworktree", &self.after_delete_worktree),
            ("beforedeletebranch", &self.before_delete_branch),
            ("afterdeletebranch", &self.after_delete_branch),
        ] {
            match value {
                Some(command) => git.config_set(&format!("{SECTION}.{key}"), command)?,
                None => git.config_unset_all(&format!("{SECTION}.{key}"))?,
            }
        }

        // Deprecated worktrunk setting (optional)
        match self.worktrunk {
            Some(val) => {
                git.config_set(
                    &format!("{SECTION}.worktrunk"),
                    if val { "true" } else { "false" },
                )?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.worktrunk"))?;
            }
        }

        // Merge detection effort level (optional)
        match self.effort {
            Some(effort) => {
                git.config_set(&format!("{SECTION}.effort"), &effort.as_u8().to_string())?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.effort"))?;
            }
        }

        // Minimum worktree age (optional)
        match self.min_age {
            Some(min_age) => {
                git.config_set(&format!("{SECTION}.minage"), &min_age.to_string())?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.minage"))?;
            }
        }

        // Minimum worktree size (optional)
        match self.min_size {
            Some(min_size) => {
                git.config_set(&format!("{SECTION}.minsize"), &min_size.to_string())?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.minsize"))?;
            }
        }

        // Analysis parallelism (optional)
        match self.jobs {
            Some(jobs) => {
                git.config_set(&format!("{SECTION}.jobs"), &jobs.to_string())?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.jobs"))?;
            }
        }

        // Forge-backed merge detection (optional)
        match self.forge {
            Some(forge) => {
                git.config_set(&format!("{SECTION}.forge"), &forge.to_string())?;
            }
            None => {
                git.config_unset_all(&format!("{SECTION}.forge"))?;
            }
        }

        Ok(())
    }

    /// Run the interactive setup wizard.
    ///
    /// Auto-detects branches and remotes, then asks the user to confirm/edit.
    ///
    /// When re-run on an already configured repository, the settings the
    /// wizard does not ask about are carried over rather than reset.
    pub fn interactive_setup(git: &Git, ui: &Ui) -> Result<Self> {
        Self::collect_setup(git, ui, true)
    }

    /// Preview setup must supply analysis settings without persisting them.
    pub fn preview_setup(git: &Git, ui: &Ui) -> Result<Self> {
        Self::collect_setup(git, ui, false)
    }

    fn collect_setup(git: &Git, ui: &Ui, persist: bool) -> Result<Self> {
        // Rebuilding from defaults after a load failure would discard unrelated settings.
        let existing = Self::try_load(git).context(
            "cannot run setup with invalid configuration; fix the reported key with `git wipe config set <key> <value>` or `git config --show-origin --get-all <key>` first",
        )?;
        // Inherited preferences alone do not make this a reconfiguration.
        let configured = match &existing {
            Some(config) => config.has_protection(git)?,
            None => false,
        };
        if configured {
            ui.heading("Reconfiguring git-wipe.");
            ui.muted("  Current values are pre-filled: press Enter at each step to keep them.");
        } else {
            ui.heading("No configuration found. Let's set up git-wipe.");
        }
        // ── Protected branches ───────────────────────────────────────

        let branches = git.local_branches()?;
        let well_known = ["main", "master", "develop", "development"];

        if branches.is_empty() {
            ui.warning("No local branches found.");
        }

        // Build selection list: branches + ability to add patterns. On a
        // re-run the current patterns drive the defaults.
        // With no stored pattern, offer the first-run choices rather than nothing.
        let protection = existing.as_ref().filter(|c| !c.protected.is_empty());
        let (defaults, extra_default) = protected_defaults(&branches, &well_known, protection);

        let mut protected: Vec<String> = if branches.is_empty() {
            // Nothing to select from: on a re-run the existing patterns come
            // back through the text prompt below.
            if existing.is_some() {
                Vec::new()
            } else {
                vec!["main".to_string()]
            }
        } else {
            ui.multi_select(
                "Which branches should be protected from deletion?",
                &branches,
                &branches,
                &defaults,
                &[],
                true,
            )?
        };

        let extra = ui.input(
            "Additional patterns to protect",
            "Comma-separated, e.g. release/*",
            &extra_default,
        )?;
        protected.extend(parse_patterns(&extra));
        let mut protected = order_like(protected, existing.as_ref().map(|c| &c.protected[..]));

        if protected.is_empty() {
            protected.push("main".to_string());
            ui.muted(&format!(
                "  Defaulting to protecting {}.",
                console::style("main").for_stderr().cyan()
            ));
        }

        // ── Ignored branches ─────────────────────────────────────────

        let ignore_default = existing
            .as_ref()
            .map(|c| c.ignore.join(", "))
            .unwrap_or_default();
        let ignore_input = ui.input(
            "Branch patterns to ignore entirely",
            "Comma-separated, e.g. wip/*",
            &ignore_default,
        )?;
        let ignore = parse_patterns(&ignore_input);

        // ── Remotes ──────────────────────────────────────────────────

        let available_remotes = git.remotes()?;
        // An unconfigured repository with no inherited remote choice must not
        // read as "all remotes": accepting the defaults would delete from each.
        let remote_policy = existing
            .as_ref()
            .filter(|c| configured || c.remotes.is_some() || c.no_remote.is_some());
        let (remotes, no_remote) = if available_remotes.is_empty() {
            let (remotes, no_remote) =
                remote_policy.map_or((None, Some(true)), |c| (c.remotes.clone(), c.no_remote));
            // Settings kept from an earlier setup may allow deletion: never claim otherwise.
            ui.muted(if no_remote == Some(true) {
                "No remotes configured. Remote deletion will remain disabled until enabled explicitly."
            } else {
                "No remotes configured. Your settings still allow deleting branches on remotes added later; set wipe.noRemote to true to disable it."
            });
            (remotes, no_remote)
        } else {
            let defaults = remote_defaults(&available_remotes, remote_policy);
            ui.muted("Selected remotes allow deleting branches on the remote repositories, not just local remote-tracking refs. Select none to disable remote deletion; fetching and local cleanup still run.");
            let selected = ui.multi_select(
                "Which remotes should merged branches be deleted from?",
                &available_remotes,
                &available_remotes,
                &defaults,
                &[],
                false,
            )?;
            let unchanged = available_remotes
                .iter()
                .zip(&defaults)
                .filter(|(_, selected)| **selected)
                .map(|(remote, _)| remote)
                .eq(selected.iter());
            // Accepting the enabled default must not turn inheritance into a local false.
            let no_remote = if !selected.is_empty()
                && remote_policy.is_some_and(|c| c.no_remote != Some(true))
            {
                remote_policy.and_then(|c| c.no_remote)
            } else {
                Some(selected.is_empty())
            };
            if unchanged && let Some(current) = remote_policy {
                // Unavailable remotes and disabled selections are not edits to the stored list.
                (current.remotes.clone(), current.no_remote)
            } else {
                (
                    resolve_remotes(selected, &available_remotes, remote_policy),
                    no_remote,
                )
            }
        };

        // ── Deprecated worktrunk setting ─────────────────────────────
        // The wizard no longer asks which tool removes worktrees. It only moves an
        // existing `wipe.worktrunk` to the setting that replaces it.
        let (worktrunk, delete_worktree) = migrate_worktrunk(ui, existing.as_ref())?;

        // ── Forge ────────────────────────────────────────────────────
        let forge = forge_step(git, ui, existing.as_ref().and_then(|c| c.forge))?;

        // ── Save ─────────────────────────────────────────────────────

        // Effort, min age, min size and jobs are deliberately not asked here:
        // they are power-user knobs with sensible defaults, set later with
        // `git wipe config set effort <n>` / `... set minage <duration>` /
        // `... set minsize <size>` / `... set jobs <n>`. Whatever a previous
        // run or `config set` stored is kept.
        let config = Self {
            protected,
            ignore,
            remotes,
            no_remote,
            worktrunk,
            delete_worktree,
            delete_branch: existing.as_ref().and_then(|c| c.delete_branch.clone()),
            // Setup does not ask about hooks; whatever was stored is kept.
            before_delete_worktree: existing
                .as_ref()
                .and_then(|c| c.before_delete_worktree.clone()),
            after_delete_worktree: existing
                .as_ref()
                .and_then(|c| c.after_delete_worktree.clone()),
            before_delete_branch: existing
                .as_ref()
                .and_then(|c| c.before_delete_branch.clone()),
            after_delete_branch: existing
                .as_ref()
                .and_then(|c| c.after_delete_branch.clone()),
            ignore_locks: existing.as_ref().and_then(|c| c.ignore_locks),
            check_busy: existing.as_ref().and_then(|c| c.check_busy),
            effort: existing.as_ref().and_then(|c| c.effort),
            min_age: existing.as_ref().and_then(|c| c.min_age),
            min_size: existing.as_ref().and_then(|c| c.min_size),
            jobs: existing.as_ref().and_then(|c| c.jobs),
            forge,
            // Setup does not prompt for destination overrides; retain power-user settings.
            forge_repos: existing.as_ref().and_then(|c| c.forge_repos.clone()),
        };
        config.finish_setup(git, ui, persist, existing.as_ref())?;

        if persist {
            // Re-read inheritance rather than returning the wizard's effective snapshot.
            Self::try_load(git)?.context("setup saved no readable configuration")
        } else {
            Ok(config)
        }
    }

    fn finish_setup(
        &self,
        git: &Git,
        ui: &Ui,
        persist: bool,
        existing: Option<&Self>,
    ) -> Result<()> {
        // Validate every answer before any write, including first-run and preview setup.
        for (key, patterns) in [("protected", &self.protected), ("ignore", &self.ignore)] {
            for pattern in patterns {
                validate_value(key, pattern)
                    .with_context(|| format!("invalid wipe.{key} pattern {pattern:?}"))?;
            }
        }
        let mut lists = Vec::new();
        for (key, answers, previous) in [
            (
                "wipe.protected",
                self.protected.as_slice(),
                existing.map(|c| c.protected.as_slice()),
            ),
            (
                "wipe.ignore",
                self.ignore.as_slice(),
                existing.map(|c| c.ignore.as_slice()),
            ),
            (
                "wipe.remote",
                self.remotes.as_deref().unwrap_or_default(),
                existing.map(|c| c.remotes.as_deref().unwrap_or_default()),
            ),
        ] {
            // Defaults deduplicate the UI choices; preserve the original records verbatim.
            if previous.is_some_and(|values| {
                order_like(values.to_vec(), None) == order_like(answers.to_vec(), None)
            }) {
                continue;
            }
            let inherited = git.config_inherited_values(key)?;
            for (origin, value) in &inherited {
                anyhow::ensure!(
                    answers.contains(value),
                    "cannot remove inherited {key} = {value} from {origin}; edit that source with `git config --file <source-path> --fixed-value --unset-all {key} <value>` (use `git config --show-origin --get-all {key}` to locate it)"
                );
            }
            let local: Vec<_> = answers
                .iter()
                .filter(|value| !inherited.iter().any(|(_, inherited)| inherited == *value))
                .cloned()
                .collect();
            lists.push((key, local));
        }
        if persist {
            // Validate the entire plan before the first write, so rejected inheritance edits
            // cannot partially persist answers from earlier questions.
            for (key, values) in lists {
                git.config_unset_all(key)?;
                for value in values {
                    git.config_add(key, &value)?;
                }
            }
            for (key, answer, previous) in [
                (
                    "wipe.noremote",
                    self.no_remote.map(|v| v.to_string()),
                    existing.and_then(|c| c.no_remote).map(|v| v.to_string()),
                ),
                (
                    "wipe.worktrunk",
                    self.worktrunk.map(|v| v.to_string()),
                    existing.and_then(|c| c.worktrunk).map(|v| v.to_string()),
                ),
                (
                    "wipe.deleteworktree",
                    self.delete_worktree.clone(),
                    existing.and_then(|c| c.delete_worktree.clone()),
                ),
                (
                    "wipe.deletebranch",
                    self.delete_branch.clone(),
                    existing.and_then(|c| c.delete_branch.clone()),
                ),
                (
                    "wipe.forge",
                    self.forge.map(|v| v.to_string()),
                    existing.and_then(|c| c.forge).map(|v| v.to_string()),
                ),
            ] {
                if answer != previous {
                    match answer {
                        Some(value) => {
                            git.config_set_scoped(key, &value, crate::git::ConfigWriteScope::Local)?
                        }
                        None => git.config_unset_all(key)?,
                    }
                }
            }
            ui.success(&format!(
                "Configuration saved to git config [{SECTION}] section."
            ));
        } else {
            ui.dry_run("Using setup answers for this preview only; configuration was not saved.");
        }
        Ok(())
    }
}

/// Move a deprecated `wipe.worktrunk` to `wipe.deleteWorktree`.
///
/// Returns the `worktrunk` and `delete_worktree` values to store. `true` is
/// offered as the `wt remove` command that reproduces it; declining keeps the
/// deprecated setting, which still works. `false` only chose Git's removal, which
/// is what an unset `wipe.deleteWorktree` does, so it is dropped without asking.
/// A `wipe.deleteWorktree` that is already set wins over the old setting.
fn migrate_worktrunk(ui: &Ui, existing: Option<&Config>) -> Result<(Option<bool>, Option<String>)> {
    let Some(existing) = existing else {
        return Ok((None, None));
    };
    let keep = (existing.worktrunk, existing.delete_worktree.clone());
    match (existing.worktrunk, &existing.delete_worktree) {
        (None, _) => Ok(keep),
        (Some(_), Some(_)) | (Some(false), None) => Ok((None, existing.delete_worktree.clone())),
        (Some(true), None) => {
            if ui.confirm(WORKTRUNK_MIGRATION_PROMPT, true)? {
                Ok((
                    None,
                    Some(crate::user_command::WORKTRUNK_RECIPE.to_string()),
                ))
            } else {
                Ok(keep)
            }
        }
    }
}

/// Offer forge-backed merge detection when a remote points at a known forge.
///
/// Only identifies forges from remote URLs: nothing is contacted, so it works
/// offline and with no credentials. Detection is best-effort, but prompt
/// cancellation must abort setup before any answers are saved.
///
/// `current` is the setting already in place (a re-run of the wizard). With
/// nothing detected there is nothing to ask, so it is kept as it is rather than
/// wiped; otherwise it only picks the default answer.
fn forge_step(git: &Git, ui: &Ui, current: Option<ForgeSetting>) -> Result<Option<ForgeSetting>> {
    let remotes = git.remotes().unwrap_or_default();
    let detections = forge::detect_remotes(git, &remotes);
    if detections.is_empty() {
        return Ok(current);
    }

    let question = forge_question(&detections);
    let confirmed = ui.confirm(&question, forge_default(current))?;
    Ok(forge_result(current, confirmed))
}

/// Whether the forge question is pre-answered "yes": only when it is enabled.
fn forge_default(current: Option<ForgeSetting>) -> bool {
    current.is_some_and(ForgeSetting::is_enabled)
}

/// The setting to store given the answer.
///
/// "Yes" keeps an enabled setting as it is (a specific kind must not be
/// downgraded to auto-detection), and "no" keeps an explicit `false`.
fn forge_result(current: Option<ForgeSetting>, confirmed: bool) -> Option<ForgeSetting> {
    if confirmed {
        current
            .filter(|f| f.is_enabled())
            .or(Some(ForgeSetting::Auto))
    } else {
        // An explicit false overrides an inherited opt-in; unsetting would expose it again.
        current.map(|_| ForgeSetting::Off)
    }
}

/// Defaults for the protected-branches step, as the multi-select preselection
/// and the text prompt for patterns that are not local branch names.
///
/// With no existing configuration the well-known branch names are selected.
/// Otherwise the existing patterns are: those naming a local branch are
/// selected, and the others (globs, deleted branches) go in the text prompt so
/// they are not silently dropped.
fn protected_defaults(
    branches: &[String],
    well_known: &[&str],
    existing: Option<&Config>,
) -> (Vec<bool>, String) {
    match existing {
        None => (
            branches
                .iter()
                .map(|b| well_known.contains(&b.as_str()))
                .collect(),
            String::new(),
        ),
        Some(config) => {
            let selected = branches
                .iter()
                .map(|b| config.protected.contains(b))
                .collect();
            let extra = config
                .protected
                .iter()
                .filter(|p| !branches.contains(p))
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            (selected, extra)
        }
    }
}

/// Preselection for the remotes step: the existing remotes (all of them when
/// the setting is "all remotes"), or `origin` on a first run.
fn remote_defaults(available: &[String], existing: Option<&Config>) -> Vec<bool> {
    match existing {
        None => available.iter().map(|r| r == "origin").collect(),
        Some(config) if config.no_remote == Some(true) => vec![false; available.len()],
        Some(config) => match &config.remotes {
            None => vec![true; available.len()],
            Some(list) => available.iter().map(|r| list.contains(r)).collect(),
        },
    }
}

/// Turn the remotes selection into the stored setting.
///
/// An empty selection is disabled separately by `no_remote`. Preserve an enabled
/// "all remotes" setting on reconfiguration so it still covers remotes added later.
fn resolve_remotes(
    selected: Vec<String>,
    available: &[String],
    existing: Option<&Config>,
) -> Option<Vec<String>> {
    if selected.is_empty() {
        // Disabling deletion is a scalar override, not removal of inherited destinations.
        // Retaining the list also makes a later re-enable restore the same policy.
        return existing.and_then(|config| config.remotes.clone());
    }
    let was_all = existing.is_some_and(|c| c.remotes.is_none() && c.no_remote != Some(true));
    if was_all && available.iter().all(|r| selected.contains(r)) {
        return None;
    }
    let previous = existing.and_then(|c| c.remotes.as_deref());
    Some(order_like(selected, previous))
}

/// Deduplicate `items`, ordering those present in `previous` as they were
/// there and the rest after them, so an unchanged answer rewrites the same
/// config values in the same order.
fn order_like(items: Vec<String>, previous: Option<&[String]>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        if !unique.contains(&item) {
            unique.push(item);
        }
    }
    if let Some(previous) = previous {
        // Stable sort: unknown items share the same key and keep their order.
        unique.sort_by_key(|i| previous.iter().position(|p| p == i).unwrap_or(usize::MAX));
    }
    unique
}

/// Offer forge detection, naming each forge kind once to keep the prompt compact.
fn forge_question(detections: &[forge::Detection]) -> String {
    let mut kinds: Vec<forge::ForgeKind> = Vec::new();
    for detection in detections {
        if !kinds.contains(&detection.kind) {
            kinds.push(detection.kind);
        }
    }

    let names = kinds
        .iter()
        .map(|kind| kind.label())
        .collect::<Vec<_>>()
        .join(", ");

    format!("{names} detected: query the pull/merge requests status?")
}

/// Load the configuration only if it is enough to run a cleanup with.
///
/// A `[wipe]` section alone is not: global preferences such as `wipe.noRemote`
/// create one in every repository, and without any protected branch there is no
/// merge target, so a run would silently find nothing to delete.
pub fn load_configured(git: &Git) -> Result<Option<Config>> {
    let Some(config) = Config::try_load(git)? else {
        return Ok(None);
    };
    Ok(config.has_protection(git)?.then_some(config))
}

/// Load config, running the interactive setup if needed.
pub fn load_or_setup(git: &Git, ui: &Ui) -> Result<Config> {
    match load_configured(git)? {
        Some(config) => Ok(config),
        None => Config::interactive_setup(git, ui),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn setup_writes_only_changed_local_answers_and_preserves_inherited_lists() -> anyhow::Result<()>
    {
        let (dir, git) = crate::test_helpers::init_repo()?;
        let source = dir.path().join("inherited.config");
        std::fs::write(
            &source,
            "[wipe]\nprotected = main\nprotected = main\nnoremote = true\nforge = true\n",
        )?;
        git.config_set("include.path", source.to_str().unwrap())?;
        git.config_set("wipe.jobs", "04")?;
        git.config_set("wipe.ignorelocks", "off")?;
        let previous = super::Config::try_load(&git)?.unwrap();
        let mut answers = previous.clone();
        answers.protected = vec!["main".into(), "release/*".into()];
        answers.no_remote = Some(false);
        answers.forge = Some(crate::forge::ForgeSetting::Off);
        let before = std::fs::read(dir.path().join(".git/config"))?;
        answers.finish_setup(&git, &crate::ui::Ui::new(), false, Some(&previous))?;
        assert_eq!(std::fs::read(dir.path().join(".git/config"))?, before);
        answers.finish_setup(&git, &crate::ui::Ui::new(), true, Some(&previous))?;
        let loaded = super::Config::try_load(&git)?.unwrap();
        assert_eq!(loaded.protected, ["main", "main", "release/*"]);
        assert_eq!(loaded.no_remote, Some(false));
        assert_eq!(loaded.forge, Some(crate::forge::ForgeSetting::Off));
        assert_eq!(git.config_get("wipe.jobs")?.as_deref(), Some("04"));
        assert_eq!(git.config_get("wipe.ignorelocks")?.as_deref(), Some("off"));
        let saved = std::fs::read(dir.path().join(".git/config"))?;
        loaded.finish_setup(&git, &crate::ui::Ui::new(), true, Some(&loaded))?;
        assert_eq!(std::fs::read(dir.path().join(".git/config"))?, saved);
        Ok(())
    }

    #[test]
    fn check_busy_roundtrips_absence_and_explicit_false() -> anyhow::Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        for value in [None, Some(false), Some(true), None] {
            let config = super::Config {
                check_busy: value,
                ..super::Config::default()
            };
            config.save(&git)?;
            assert_eq!(super::Config::try_load(&git)?.unwrap().check_busy, value);
        }
        assert!(super::validate_value("checkbusy", "invalid").is_err());
        Ok(())
    }
    use super::*;

    #[test]
    fn ignore_locks_roundtrips_absence_and_both_boolean_values() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        for ignore_locks in [None, Some(false), Some(true), None] {
            Config {
                ignore_locks,
                ..Config::default()
            }
            .save(&git)?;
            assert_eq!(Config::try_load(&git)?.unwrap().ignore_locks, ignore_locks);
        }
        for (value, expected) in [("yes", true), ("off", false), ("1", true), ("0", false)] {
            validate_value("ignorelocks", value)?;
            git.config_set("wipe.ignorelocks", value)?;
            assert_eq!(
                Config::try_load(&git)?.unwrap().ignore_locks,
                Some(expected)
            );
        }
        assert!(validate_value("ignorelocks", "*.lock").is_err());
        git.config_set("wipe.ignorelocks", "invalid")?;
        assert!(Config::try_load(&git).is_err());
        Ok(())
    }

    #[test]
    fn preview_setup_preserves_configuration_and_live_setup_saves_answers() -> Result<()> {
        let (dir, git) = crate::test_helpers::init_repo()?;
        let path = dir.path().join(".git/config");
        let before = std::fs::read(&path)?;
        let cfg = Config {
            no_remote: Some(true),
            protected: vec!["release/*".into()],
            ..Config::default()
        };
        cfg.finish_setup(&git, &Ui::new(), false, None)?;
        assert_eq!(std::fs::read(&path)?, before);
        assert_eq!(cfg.protected, ["release/*"]);
        cfg.finish_setup(&git, &Ui::new(), true, None)?;
        assert_eq!(Config::try_load(&git)?.unwrap().protected, cfg.protected);
        assert_eq!(Config::try_load(&git)?.unwrap().no_remote, Some(true));
        Ok(())
    }

    #[test]
    fn validate_value_accepts_what_try_load_accepts() {
        for (key, value) in [
            ("protected", "release/*"),
            ("ignore", "wip/*"),
            ("remote", "origin"),
            ("worktrunk", "yes"),
            ("worktrunk", "false"),
            ("effort", "3"),
            ("minage", "2h"),
            ("minsize", "100M"),
            ("jobs", "4"),
            ("forge", "gitlab"),
        ] {
            assert!(
                validate_value(key, value).is_ok(),
                "{key}={value} should be accepted"
            );
        }
    }

    #[test]
    fn validate_value_rejects_bad_values_and_unknown_keys() {
        for (key, value) in [
            ("worktrunk", "maybe"),
            ("effort", "9"),
            ("minage", "soon"),
            ("minsize", "big"),
            ("jobs", "0"),
            ("forge", "bitbucket"),
            ("nonsense", "x"),
        ] {
            assert!(
                validate_value(key, value).is_err(),
                "{key}={value} should be rejected"
            );
        }
    }

    #[test]
    fn worktrunk_uses_git_boolean_spellings() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        git.config_add("wipe.protected", "main")?;

        git.config_set("wipe.worktrunk", "on")?;
        assert_eq!(Config::try_load(&git)?.unwrap().worktrunk, Some(true));

        git.config_set("wipe.worktrunk", "no")?;
        assert_eq!(Config::try_load(&git)?.unwrap().worktrunk, Some(false));

        git.config_set("wipe.worktrunk", "maybe")?;
        assert!(Config::try_load(&git).is_err());
        Ok(())
    }

    #[test]
    fn config_load_returns_none_when_not_configured() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        let config = Config::try_load(&git)?;
        assert!(config.is_none());
        Ok(())
    }

    #[test]
    fn config_save_and_load_roundtrip() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            protected: vec!["main".to_string(), "release/*".to_string()],
            ignore: Vec::new(),
            remotes: Some(vec!["origin".to_string()]),
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert_eq!(loaded.protected, config.protected);
        assert_eq!(loaded.remotes, config.remotes);
        assert_eq!(loaded.worktrunk, config.worktrunk);
        Ok(())
    }

    #[test]
    fn a_configuration_without_remotes_can_be_saved() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert!(loaded.remotes.is_none());
        Ok(())
    }

    #[test]
    fn the_default_configuration_protects_main_and_master() {
        let config = Config::default();
        assert_eq!(config.protected, vec!["main", "master"]);
        assert!(config.ignore.is_empty());
        assert!(config.remotes.is_none());
        assert!(config.worktrunk.is_none());
    }

    #[test]
    fn parse_patterns_splits_trims_and_drops_empties() {
        assert!(parse_patterns("").is_empty());
        assert!(parse_patterns("   ").is_empty());
        assert!(parse_patterns(",,").is_empty());
        assert_eq!(parse_patterns("wip/*"), vec!["wip/*".to_string()]);
        assert_eq!(
            parse_patterns(" wip/* , scratch ,, tmp"),
            vec![
                "wip/*".to_string(),
                "scratch".to_string(),
                "tmp".to_string()
            ]
        );
    }

    #[test]
    fn ignore_patterns_survive_a_save_and_reload() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            protected: vec!["main".to_string()],
            ignore: vec!["wip/*".to_string(), "scratch".to_string()],
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert_eq!(loaded.ignore, config.ignore);
        Ok(())
    }

    #[test]
    fn config_ignore_defaults_to_empty_when_key_absent() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        }
        .save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert!(loaded.ignore.is_empty());
        Ok(())
    }

    #[test]
    fn config_save_clears_removed_ignore_patterns() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        Config {
            protected: vec!["main".to_string()],
            ignore: vec!["wip/*".to_string()],
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        }
        .save(&git)?;

        Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        }
        .save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert!(loaded.ignore.is_empty());
        Ok(())
    }

    #[test]
    fn config_save_overwrites_previous() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config1 = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: Some(vec!["origin".to_string()]),
            no_remote: None,
            worktrunk: Some(true),
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config1.save(&git)?;

        let config2 = Config {
            protected: vec!["develop".to_string(), "release/*".to_string()],
            ignore: Vec::new(),
            remotes: Some(vec!["upstream".to_string()]),
            no_remote: None,
            worktrunk: Some(false),
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config2.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert_eq!(loaded.protected, vec!["develop", "release/*"]);
        assert_eq!(loaded.remotes, Some(vec!["upstream".to_string()]));
        assert_eq!(loaded.worktrunk, Some(false));
        Ok(())
    }

    #[test]
    fn effort_survives_a_save_and_reload() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            effort: Some(Effort::Thorough),
            ..Config::default()
        };
        config.save(&git)?;
        assert_eq!(
            Config::try_load(&git)?.expect("config should exist").effort,
            Some(Effort::Thorough)
        );

        // Unsetting it removes the key entirely, falling back to the default.
        let config = Config {
            effort: None,
            ..Config::default()
        };
        config.save(&git)?;
        assert!(
            Config::try_load(&git)?
                .expect("config should exist")
                .effort
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn config_effort_rejects_an_invalid_stored_value() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        Config::default().save(&git)?;
        git.config_set(&format!("{SECTION}.effort"), "9")?;

        let err = Config::try_load(&git).expect_err("invalid effort must fail to load");
        assert!(
            format!("{err:#}").contains("wipe.effort"),
            "error should name the offending key, got: {err:#}"
        );
        Ok(())
    }

    #[test]
    fn min_size_survives_a_save_and_reload() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            min_size: Some("100M".parse().unwrap()),
            ..Config::default()
        };
        config.save(&git)?;
        assert_eq!(
            Config::try_load(&git)?
                .expect("config should exist")
                .min_size,
            Some("100M".parse().unwrap())
        );

        // Unsetting it removes the key entirely, falling back to the default.
        let config = Config {
            min_size: None,
            ..Config::default()
        };
        config.save(&git)?;
        assert!(
            Config::try_load(&git)?
                .expect("config should exist")
                .min_size
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn hooks_roundtrip_and_unsetting_them_removes_the_keys() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            before_delete_worktree: Some("./before-wt".into()),
            after_delete_worktree: Some("./after-wt".into()),
            before_delete_branch: Some("./before-branch".into()),
            after_delete_branch: Some("./after-branch".into()),
            ..Config::default()
        };
        config.save(&git)?;
        let loaded = Config::try_load(&git)?.expect("saved");
        assert_eq!(loaded.before_delete_worktree, config.before_delete_worktree);
        assert_eq!(loaded.after_delete_worktree, config.after_delete_worktree);
        assert_eq!(loaded.before_delete_branch, config.before_delete_branch);
        assert_eq!(loaded.after_delete_branch, config.after_delete_branch);

        Config::default().save(&git)?;
        let loaded = Config::try_load(&git)?.expect("saved");
        assert!(loaded.before_delete_worktree.is_none() && loaded.after_delete_branch.is_none());

        // A blank stored hook would silently do nothing, so loading refuses it.
        git.config_set(&format!("{SECTION}.beforedeletebranch"), "  ")?;
        assert!(Config::try_load(&git).is_err());
        Ok(())
    }

    #[test]
    fn delete_commands_roundtrip_and_an_empty_stored_command_is_rejected() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            delete_worktree: Some("mise wt:remove \"$GIT_WIPE_BRANCH\"".into()),
            delete_branch: Some("git branch -D \"$GIT_WIPE_BRANCH\"".into()),
            ..Config::default()
        };
        config.save(&git)?;
        let loaded = Config::try_load(&git)?.expect("saved");
        assert_eq!(loaded.delete_worktree, config.delete_worktree);
        assert_eq!(loaded.delete_branch, config.delete_branch);

        // Unsetting removes the keys, which restores Git's own deletion.
        Config::default().save(&git)?;
        let loaded = Config::try_load(&git)?.expect("saved");
        assert!(loaded.delete_worktree.is_none() && loaded.delete_branch.is_none());

        // An empty command would report success without deleting anything.
        git.config_set(&format!("{SECTION}.deleteworktree"), " ")?;
        let err = Config::try_load(&git).expect_err("an empty command must fail to load");
        assert!(
            format!("{err:#}").contains("wipe.deleteWorktree"),
            "error should name the offending key, got: {err:#}"
        );
        Ok(())
    }

    #[test]
    fn migrating_worktrunk_only_rewrites_a_true_setting_the_user_accepts() -> Result<()> {
        let ui = Ui::new();
        let with = |worktrunk, delete_worktree: Option<&str>| Config {
            worktrunk,
            delete_worktree: delete_worktree.map(str::to_string),
            ..Config::default()
        };

        // Nothing to migrate.
        assert_eq!(migrate_worktrunk(&ui, None)?, (None, None));
        assert_eq!(
            migrate_worktrunk(&ui, Some(&with(None, None)))?,
            (None, None)
        );
        // `false` only chose Git's removal, which is the default: dropped without asking.
        assert_eq!(
            migrate_worktrunk(&ui, Some(&with(Some(false), None)))?,
            (None, None)
        );
        // An existing command wins; the old setting is dropped without asking.
        assert_eq!(
            migrate_worktrunk(&ui, Some(&with(Some(true), Some("mine"))))?,
            (None, Some("mine".to_string()))
        );
        Ok(())
    }

    #[test]
    fn config_min_size_rejects_an_invalid_stored_value() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        Config::default().save(&git)?;
        git.config_set(&format!("{SECTION}.minsize"), "5x")?;

        let err = Config::try_load(&git).expect_err("invalid minsize must fail to load");
        assert!(
            format!("{err:#}").contains("wipe.minsize"),
            "error should name the offending key, got: {err:#}"
        );
        Ok(())
    }

    #[test]
    fn config_jobs_roundtrips_and_rejects_invalid_stored_values() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            jobs: Some(4),
            forge: None,
            ..Config::default()
        };
        config.save(&git)?;
        assert_eq!(Config::try_load(&git)?.expect("saved").jobs, Some(4));

        // Unsetting removes the key rather than storing a sentinel.
        Config::default().save(&git)?;
        assert!(Config::try_load(&git)?.expect("saved").jobs.is_none());

        // Zero is a mistake, not a request for "auto".
        git.config_set(&format!("{SECTION}.jobs"), "0")?;
        let err = Config::try_load(&git).expect_err("jobs = 0 must fail to load");
        assert!(
            format!("{err:#}").contains("wipe.jobs"),
            "error should name the offending key, got: {err:#}"
        );

        git.config_set(&format!("{SECTION}.jobs"), "lots")?;
        assert!(Config::try_load(&git).is_err());
        Ok(())
    }

    #[test]
    fn worktrunk_survives_a_save_and_reload() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        // Save with worktrunk enabled
        let config = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: Some(true),
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert_eq!(loaded.worktrunk, Some(true));

        // Overwrite with worktrunk disabled
        let config2 = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: Some(false),
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config2.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert_eq!(loaded.worktrunk, Some(false));

        // Overwrite with worktrunk unset
        let config3 = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config3.save(&git)?;

        let loaded = Config::try_load(&git)?.expect("config should exist");
        assert!(loaded.worktrunk.is_none());
        Ok(())
    }

    #[test]
    fn load_or_setup_returns_existing_config() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;

        let config = Config {
            protected: vec!["main".to_string()],
            ignore: Vec::new(),
            remotes: None,
            no_remote: None,
            worktrunk: None,
            delete_worktree: None,
            delete_branch: None,
            before_delete_worktree: None,
            after_delete_worktree: None,
            before_delete_branch: None,
            after_delete_branch: None,
            ignore_locks: None,
            check_busy: None,
            effort: None,
            min_age: None,
            min_size: None,
            jobs: None,
            forge: None,
            forge_repos: None,
        };
        config.save(&git)?;

        // load_or_setup should return the saved config without triggering setup
        let ui = Ui::new();
        let loaded = load_or_setup(&git, &ui)?;
        assert_eq!(loaded.protected, vec!["main"]);
        assert!(loaded.remotes.is_none());
        Ok(())
    }

    #[test]
    fn forge_setting_roundtrips_through_git_config() -> Result<()> {
        use crate::forge::ForgeKind;
        let (_dir, git) = crate::test_helpers::init_repo()?;

        for forge in [
            None,
            Some(ForgeSetting::Off),
            Some(ForgeSetting::Auto),
            Some(ForgeSetting::Kind(ForgeKind::GitLab)),
        ] {
            let config = Config {
                forge,
                ..Config::default()
            };
            config.save(&git)?;
            let loaded = Config::try_load(&git)?.expect("config should exist");
            assert_eq!(loaded.forge, forge);
        }
        Ok(())
    }

    #[test]
    fn repository_overrides_roundtrip_in_order_and_are_removed_when_unset() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        let mut config = Config {
            forge_repos: Some(vec![
                "upstream".into(),
                "git@gitlab.com:group/sub/project.git".into(),
            ]),
            ..Config::default()
        };
        config.save(&git)?;
        assert_eq!(Config::try_load(&git)?.unwrap(), config);
        let loaded = load_or_setup(&git, &Ui::new())?;
        assert_eq!(loaded.forge_repos, config.forge_repos);
        // Saving while disabled must retain overrides for the next opt-in run.
        config.forge = Some(ForgeSetting::Off);
        config.save(&git)?;
        assert_eq!(Config::try_load(&git)?.unwrap(), config);
        config.forge_repos = None;
        config.save(&git)?;
        assert!(git.config_get_all("wipe.forgerepo")?.is_empty());
        assert_eq!(Config::try_load(&git)?.unwrap().forge_repos, None);
        Ok(())
    }

    #[test]
    fn forge_is_stored_as_wipe_forge() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        Config {
            forge: Some(ForgeSetting::Auto),
            ..Config::default()
        }
        .save(&git)?;
        assert_eq!(git.config_get("wipe.forge")?.as_deref(), Some("true"));
        Ok(())
    }

    #[test]
    fn invalid_forge_in_git_config_is_reported() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        Config::default().save(&git)?;
        git.config_set("wipe.forge", "bitbucket")?;
        let err = Config::try_load(&git).unwrap_err();
        assert!(format!("{err:#}").contains("wipe.forge"), "{err:#}");
        Ok(())
    }

    #[test]
    fn forge_question_concisely_names_the_detected_forges() {
        use crate::forge::{Detection, ForgeKind};
        let one = [Detection {
            remote: "origin".into(),
            kind: ForgeKind::GitHub,
            host: "github.com".into(),
        }];
        let question = forge_question(&one);
        assert_eq!(
            question,
            "GitHub detected: query the pull/merge requests status?"
        );

        let two = [
            one[0].clone(),
            Detection {
                remote: "mirror".into(),
                kind: ForgeKind::GitLab,
                host: "gitlab.com".into(),
            },
        ];
        let question = forge_question(&two);
        assert_eq!(
            question,
            "GitHub, GitLab detected: query the pull/merge requests status?"
        );
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    const WELL_KNOWN: [&str; 4] = ["main", "master", "develop", "development"];

    #[test]
    fn protected_defaults_use_well_known_names_on_first_run() {
        let branches = strings(&["main", "feature", "develop"]);
        let (selected, extra) = protected_defaults(&branches, &WELL_KNOWN, None);
        assert_eq!(selected, vec![true, false, true]);
        assert_eq!(extra, "");
    }

    #[test]
    fn protected_defaults_follow_existing_patterns() {
        let branches = strings(&["main", "dev"]);
        let config = Config {
            protected: strings(&["main", "release/*", "gone"]),
            ..Config::default()
        };
        let (selected, extra) = protected_defaults(&branches, &WELL_KNOWN, Some(&config));
        // `master`-style well-known names are not forced back on.
        assert_eq!(selected, vec![true, false]);
        assert_eq!(extra, "release/*, gone");
    }

    #[test]
    fn remote_defaults_follow_existing_setting() {
        let available = strings(&["origin", "upstream"]);
        assert_eq!(remote_defaults(&available, None), vec![true, false]);

        let subset = Config {
            remotes: Some(strings(&["upstream"])),
            ..Config::default()
        };
        assert_eq!(
            remote_defaults(&available, Some(&subset)),
            vec![false, true]
        );

        let all = Config {
            remotes: None,
            ..Config::default()
        };
        assert_eq!(remote_defaults(&available, Some(&all)), vec![true, true]);
    }

    #[test]
    fn resolve_remotes_keeps_all_remotes_semantics() {
        let available = strings(&["origin", "upstream"]);
        let all = Config {
            remotes: None,
            ..Config::default()
        };
        // Everything selected on an "all remotes" config stays "all".
        assert_eq!(
            resolve_remotes(available.clone(), &available, Some(&all)),
            None
        );
        // A subset is stored explicitly.
        assert_eq!(
            resolve_remotes(strings(&["origin"]), &available, Some(&all)),
            Some(strings(&["origin"]))
        );
        // First run with everything selected is explicit, as before.
        assert_eq!(
            resolve_remotes(available.clone(), &available, None),
            Some(available.clone())
        );
        // Empty answers have no list; the wizard persists no_remote separately.
        assert_eq!(resolve_remotes(Vec::new(), &available, None), None);
    }

    #[test]
    fn resolve_remotes_keeps_previous_order() {
        let available = strings(&["origin", "upstream"]);
        let config = Config {
            remotes: Some(strings(&["upstream", "origin"])),
            ..Config::default()
        };
        assert_eq!(
            resolve_remotes(available.clone(), &available, Some(&config)),
            Some(strings(&["upstream", "origin"]))
        );
    }

    #[test]
    fn disabled_remote_deletion_preselects_nothing_and_reenables_explicit_destinations() {
        let available = strings(&["origin", "upstream"]);
        let config = Config {
            no_remote: Some(true),
            ..Config::default()
        };
        assert_eq!(remote_defaults(&available, Some(&config)), [false, false]);
        assert_eq!(
            resolve_remotes(available.clone(), &available, Some(&config)),
            Some(available)
        );
    }

    #[test]
    fn no_remote_roundtrips_absence_true_and_explicit_false() -> Result<()> {
        let (_dir, git) = crate::test_helpers::init_repo()?;
        for no_remote in [None, Some(true), Some(false), None] {
            let config = Config {
                no_remote,
                ..Config::default()
            };
            config.save(&git)?;
            assert_eq!(Config::try_load(&git)?.unwrap().no_remote, no_remote);
        }
        for (value, expected) in [("yes", true), ("off", false), ("1", true), ("0", false)] {
            // Legacy mixed-case keys must remain usable with canonical lowercase lookups.
            validate_value("noRemote", value)?;
            git.config_set("wipe.noRemote", value)?;
            assert_eq!(Config::try_load(&git)?.unwrap().no_remote, Some(expected));
        }
        assert!(validate_value("noremote", "sometimes").is_err());
        git.config_set("wipe.noremote", "sometimes")?;
        assert!(
            Config::try_load(&git)
                .unwrap_err()
                .to_string()
                .contains("wipe.noremote")
        );
        Ok(())
    }

    #[test]
    fn forge_answers_preserve_existing_setting() {
        use crate::forge::ForgeKind;
        let kind = Some(ForgeSetting::Kind(ForgeKind::GitLab));

        assert!(!forge_default(None));
        assert!(!forge_default(Some(ForgeSetting::Off)));
        assert!(forge_default(Some(ForgeSetting::Auto)));
        assert!(forge_default(kind));

        assert_eq!(forge_result(None, true), Some(ForgeSetting::Auto));
        assert_eq!(forge_result(None, false), None);
        assert_eq!(
            forge_result(Some(ForgeSetting::Off), true),
            Some(ForgeSetting::Auto)
        );
        assert_eq!(
            forge_result(Some(ForgeSetting::Off), false),
            Some(ForgeSetting::Off)
        );
        assert_eq!(forge_result(kind, true), kind);
        assert_eq!(forge_result(kind, false), Some(ForgeSetting::Off));
    }

    /// Feeding the defaults back as the answers must rebuild the same config.
    #[test]
    fn defaults_fed_back_reproduce_the_config() {
        let branches = strings(&["main", "dev", "topic"]);
        let available = strings(&["origin", "upstream"]);
        let config = Config {
            protected: strings(&["release/*", "main", "dev"]),
            ignore: strings(&["wip/*", "tmp/*"]),
            remotes: Some(strings(&["upstream", "origin"])),
            ..Config::default()
        };

        let (selected_flags, extra) = protected_defaults(&branches, &WELL_KNOWN, Some(&config));
        let selected: Vec<String> = branches
            .iter()
            .zip(&selected_flags)
            .filter(|(_, on)| **on)
            .map(|(b, _)| b.clone())
            .collect();
        let mut protected = selected;
        protected.extend(parse_patterns(&extra));
        let protected = order_like(protected, Some(&config.protected));
        assert_eq!(protected, config.protected);

        let ignore = parse_patterns(&config.ignore.join(", "));
        assert_eq!(ignore, config.ignore);

        let flags = remote_defaults(&available, Some(&config));
        let picked: Vec<String> = available
            .iter()
            .zip(&flags)
            .filter(|(_, on)| **on)
            .map(|(r, _)| r.clone())
            .collect();
        assert_eq!(
            resolve_remotes(picked, &available, Some(&config)),
            config.remotes
        );
    }
}
