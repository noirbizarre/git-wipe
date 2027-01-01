//! Command-line surface: flags, subcommands and their help text.
//!
//! Parsed with clap into [`Cli`] and [`ConfigAction`], which `main` dispatches.

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Args, Parser, Subcommand};
use console_colors::ColorArgs;

use crate::duration::MinAge;
use crate::forge::setting::ForgeSetting;
use crate::size::Size;

/// The colours of `--help`. Clap's defaults are only bold and underlined.
///
/// ANSI palette colours rather than RGB, so they follow the terminal's theme.
/// Errors keep clap's own colours.
const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Magenta.on_default());

/// Wipe out merged local branches and worktrees.
///
/// Detects branches that have been merged into your main branch(es) and offers
/// to delete them — both locally and on configured remotes. Also handles
/// orphaned worktree cleanup.
///
/// On first run, an interactive setup wizard stores preferences in the
/// git config `[wipe]` section.
///
/// With --json, human-readable output is suppressed, except --verbose command
/// logs on stderr. Piped JSON is compact and uncolored, even with --color.
#[derive(Parser, Debug)]
#[command(
    name = "git-wipe",
    version,
    about,
    long_about,
    styles = STYLES,
    // `wrap_help` follows the terminal's width; very long lines are hard to read.
    max_term_width = 100,
)]
pub struct Cli {
    /// Skip all confirmation prompts (auto-confirm deletions)
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Force-remove dirty or busy worktrees
    ///
    /// Without this flag the forced-removal prompt defaults to nothing
    /// selected, and with --yes (or --json) dirty worktrees are skipped
    /// entirely. Interactively, --force pre-selects them; you can still
    /// uncheck any entry.
    #[arg(short = 'f', long)]
    pub force: bool,

    /// Show what would be done without actually doing it
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Show git commands being executed
    #[arg(short, long)]
    pub verbose: bool,

    /// Skip phase 1 remote fetch/prune (phase 2 pulls still fetch their upstreams)
    #[arg(long)]
    pub no_fetch: bool,

    /// Skip phase 2 upstream fetching and fast-forwarding of target branches
    #[arg(long)]
    pub no_pull: bool,

    /// Only clean local branches (skip remote deletion)
    #[arg(long, conflicts_with = "remote_only")]
    pub local_only: bool,

    /// Only clean remote branches (skip local branches and worktrees)
    ///
    /// When wipe.noremote is true, also supply --remote <NAME> to explicitly
    /// enable deletion on the chosen remote repositories for this run.
    #[arg(long)]
    pub remote_only: bool,

    /// Delete merged branches on this remote repository (repeat for several)
    ///
    /// Overrides wipe.noremote and wipe.remote for deletion only; fetching is
    /// unchanged. Deletes branches on remote repositories, not just local
    /// remote-tracking refs. Local branches and worktrees are still cleaned
    /// unless --remote-only is supplied.
    #[arg(long = "remote", value_name = "NAME", conflicts_with = "local_only")]
    pub remotes: Vec<String>,

    /// Skip worktree cleanup
    #[arg(long)]
    pub no_worktrees: bool,

    /// With --yes, also delete branches whose upstream branch was deleted
    ///
    /// These branches are always listed for interactive selection. A deleted
    /// upstream does not prove the branch was merged, so they are only taken
    /// non-interactively with this flag; interactively they are pre-selected
    /// unless their worktree is dirty, or a forge is consulted and does not report a
    /// merged or closed request.
    /// Requires up-to-date remote-tracking refs, so it has no effect when
    /// --no-fetch is used outside of --dry-run.
    #[arg(long)]
    pub delete_gone: bool,

    #[command(flatten)]
    pub analysis: AnalysisArgs,

    /// Output a single JSON document to stdout (implies --yes)
    // One line only: a longer description of a global option makes clap put a blank
    // line between all the options of every subcommand.
    #[arg(long, global = true)]
    pub json: bool,

    /// The `--color` and `--no-color` options.
    #[command(flatten)]
    pub color: ColorArgs,

    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Analysis options belong to cleanup and status, not configuration commands.
#[derive(Args, Debug, Clone, Default)]
pub struct AnalysisArgs {
    /// Treat dependency lock-file changes as dirty (overrides wipe.ignorelocks)
    #[arg(long)]
    pub no_ignore_locks: bool,

    /// How thorough merge detection should be (default: 2)
    ///
    /// Levels are cumulative:
    /// 1: ancestor merges only (`git branch --merged`), fastest.
    /// 2: adds cherry-pick, tree SHA and empty diff detection.
    /// 3: adds patch-id, simulated merge and squash patch-id detection, the slowest.
    // Verbatim, because clap would join the levels into one paragraph.
    #[arg(long, verbatim_doc_comment, value_name = "LEVEL", value_parser = clap::value_parser!(u8).range(1..=3))]
    pub effort: Option<u8>,

    /// Skip worktrees changed less than this long ago (default: 0s)
    ///
    /// Accepts a single value and unit: 30s, 15m, 2h, 7d, 1w — or a bare 0 to
    /// disable the guard. Age is measured from the last real change in the
    /// worktree. Protects a worktree you just created from the default branch
    /// from being removed along with its "merged" branch.
    ///
    /// On `status` this is a filter instead of a guard: only entries at least
    /// this old are listed, and the configured `wipe.minage` is not inherited.
    #[arg(long, value_name = "DURATION")]
    pub min_age: Option<MinAge>,

    /// Skip worktrees smaller than this on disk (default: 0B)
    ///
    /// Accepts a single value and unit: 512B, 100K, 100M, 2G — binary units —
    /// or a bare 0 to disable the filter/guard.
    ///
    /// On a wipe run smaller worktrees are left in place, and so are their
    /// branches (reported as `too_small`). On `status` this is a display filter instead, and the
    /// configured `wipe.minsize` is not inherited — same reasoning as
    /// `--min-age`.
    ///
    /// Computing a worktree's size walks its directory tree, so sizing is
    /// skipped unless this, --size or, on a wipe run, wipe.minsize is set.
    #[arg(long, value_name = "SIZE")]
    pub min_size: Option<Size>,

    /// Compute and show worktree sizes, without filtering or excluding anything
    ///
    /// Implied by a non-zero --min-size. Exists so sizes can be inspected
    /// without setting a threshold.
    #[arg(long)]
    pub size: bool,

    /// Number of git probes to run at once during analysis (default: CPU count)
    ///
    /// Analysis spends its time waiting on independent, read-only git commands;
    /// overlapping them shortens the pause before the first prompt. The results
    /// are identical whatever the value — only the wall clock changes.
    ///
    /// Fetching, pulling, deleting branches and removing worktrees always run
    /// serially. `--verbose` forces 1 so the echoed commands stay in order.
    #[arg(short = 'j', long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub jobs: Option<u32>,

    /// Protect worktrees used by live processes (default: enabled)
    ///
    /// Also adds the informational busy status. Overrides wipe.checkbusy.
    /// Only explicit --force bypasses this protection during cleanup.
    #[arg(long, overrides_with = "no_check_busy")]
    pub check_busy: bool,

    /// Skip process-table scanning (overrides wipe.checkbusy)
    #[arg(long, overrides_with = "check_busy")]
    pub no_check_busy: bool,

    /// Ask the forge which requests were merged or closed, before trying git (networked)
    ///
    /// Squash and rebase merges rewrite history, so git can only guess at them.
    /// The forge knows: with this flag, the pull/merge request state of each
    /// branch is looked up first, and only the branches it cannot settle go
    /// through the offline strategies. Branches it settles are reported as
    /// `pr-merged` or `pr-closed`. Closed-unmerged requests qualify for the same
    /// cleanup, including worktrees and remote branches.
    ///
    /// Without a value the forge is identified from each remote URL (GitHub,
    /// GitLab, Gitea and Forgejo). Pass `--forge=<KIND>` (github, gitlab,
    /// gitea or forgejo) for a self-hosted instance whose host name does not
    /// give it away. A branch only qualifies if the request ended exactly at
    /// the branch tip or, on GitHub, if a merged request was force-pushed away
    /// from that tip, as happens to stacked pull requests.
    ///
    /// This sends branch names to the forge. Tokens come from the environment,
    /// never from git config: GITHUB_TOKEN or GH_TOKEN (GH_ENTERPRISE_TOKEN
    /// or GITHUB_ENTERPRISE_TOKEN for Enterprise Server), GITLAB_TOKEN or GL_TOKEN, GITEA_TOKEN or
    /// FORGEJO_TOKEN. GitHub requires one; the others also work anonymously on
    /// public projects.
    ///
    /// If the forge cannot be reached or refuses the request, a warning is
    /// shown and the offline strategies run as usual. Enabled permanently with
    /// `git wipe config set forge true`.
    #[arg(
        long,
        value_name = "KIND",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "true"
    )]
    pub forge: Option<ForgeSetting>,

    /// Repository to query for merged or closed requests (repeat for several)
    ///
    /// Accepts a Git remote name or repository URL. Replaces wipe.forgerepo.
    /// By default, uses the tracking remotes of protected branches, otherwise
    /// upstream, then origin. Does not enable forge access by itself.
    #[arg(long, value_name = "REMOTE-OR-URL")]
    pub forge_repo: Vec<String>,

    /// Do not consult the forge (overrides config)
    #[arg(long, overrides_with = "forge")]
    pub no_forge: bool,
}

// Keep runtime consumers focused on effective options rather than their CLI placement.
impl std::ops::Deref for Cli {
    type Target = AnalysisArgs;
    fn deref(&self) -> &Self::Target {
        &self.analysis
    }
}

impl std::ops::DerefMut for Cli {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.analysis
    }
}

impl Cli {
    /// Merge status-local arguments after root arguments, preserving CLI order.
    pub fn resolve_analysis_args(&mut self) {
        if let Some(Command::Status { analysis, .. }) = &mut self.command {
            let later = std::mem::take(analysis);
            self.analysis.effort = later.effort.or(self.analysis.effort);
            self.analysis.jobs = later.jobs.or(self.analysis.jobs);
            self.analysis.min_age = later.min_age.or(self.analysis.min_age);
            self.analysis.min_size = later.min_size.or(self.analysis.min_size);
            self.analysis.size |= later.size;
            self.analysis.no_ignore_locks |= later.no_ignore_locks;
            self.analysis.forge_repo.extend(later.forge_repo);
            // A later member of an override pair replaces the whole earlier pair.
            if later.check_busy || later.no_check_busy {
                self.analysis.check_busy = later.check_busy;
                self.analysis.no_check_busy = later.no_check_busy;
            }
            if later.forge.is_some() || later.no_forge {
                self.analysis.forge = later.forge;
                self.analysis.no_forge = later.no_forge;
            }
        }
    }

    /// Whether prompts should be skipped.
    ///
    /// JSON output implies `--yes`: prompts would corrupt the document and
    /// hang non-interactive callers.
    pub fn effective_yes(&self) -> bool {
        self.yes || self.json
    }
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Run or re-run the interactive setup wizard
    Setup,

    /// Manage git-wipe configuration
    Config {
        /// Read or write user-wide Git configuration (works outside repositories)
        #[arg(long, global = true)]
        global: bool,
        #[command(subcommand)]
        action: ConfigAction,
    },

    /// Show a read-only inventory of local branches and worktrees
    ///
    /// One line per worktree and per branch without a worktree, oldest first,
    /// with an age and a combined status. Nothing is fetched, nothing is
    /// prompted and nothing is modified, so it is safe to run at any time —
    /// including in a repository git-wipe has never been configured in.
    ///
    /// Merge detection honours --effort and --jobs; --effort 1 is the fast
    /// path. Because remotes are never fetched, `gone` reflects the
    /// remote-tracking refs as they are on disk and may be stale.
    ///
    /// Ignored branches are not listed, since git-wipe treats them as
    /// non-existent everywhere else.
    #[command(alias = "list")]
    Status {
        #[command(flatten)]
        analysis: AnalysisArgs,
        /// Only list branches detected as merged, or whose request was merged or closed
        #[arg(long)]
        merged: bool,
    },
}

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigAction {
    /// Display current configuration
    List,

    /// Replace a configuration value in the selected scope
    // The details are in `after_help`: a longer description here would make clap put a
    // blank line between all the options.
    #[command(after_help = "Examples:
  git wipe config set --global effort 3
  git wipe config get --global effort
  git wipe config set protected main
  git wipe config add protected 'release/*'
  git wipe config remove protected 'release/*'
  git wipe config add ignore 'wip/*'
  git wipe config remove ignore 'wip/*'
  git wipe config add remote origin
  git wipe config set noremote false
  git wipe config remove remote origin
  git wipe config add forgerepo upstream
  git wipe config remove forgerepo upstream
  git wipe config set branch.main.wipe-protected true
  git wipe config unset branch.main.wipe-protected
  git wipe config set branch.topic.wipe-ignored true
  git wipe config unset branch.topic.wipe-ignored

List keys: protected, ignore, remote, forgerepo.
Other keys: deleteWorktree, deleteBranch, beforeDeleteWorktree, afterDeleteWorktree, \
beforeDeleteBranch, afterDeleteBranch, noRemote, ignoreLocks, checkBusy, effort, minAge, \
minSize, jobs, forge.

Short keys refer to wipe.<key>; full wipe keys and per-branch wipe flags are also accepted. \
Key names are not case-sensitive. Without --global, writes target repository-local config. \
List replacement does not erase values inherited from other scopes.

Remote edits do not enable deletion; set noRemote false explicitly. deleteWorktree, \
deleteBranch and the before/after hooks hold shell commands; see the README for the \
GIT_WIPE_* variables they receive.")]
    Set {
        /// Configuration key (e.g. effort, wipe.effort, branch.main.wipe-protected)
        key: String,
        /// Value to set
        value: String,
    },

    /// Read a stored value (last value wins; absent keys exit 1)
    Get {
        key: String,
        /// Print every value in Git configuration order
        #[arg(long)]
        all: bool,
    },
    /// Append a value without replacing existing entries
    Add { key: String, value: String },
    /// Remove every exact occurrence of a value in the selected scope
    Remove { key: String, value: String },
    /// Remove all values for a key in the selected scope
    Unset { key: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use console_colors::ColorChoice;

    #[test]
    fn explicit_remotes_are_repeatable_without_disabling_local_cleanup() {
        let cli = Cli::parse_from(["git-wipe", "--remote", "origin", "--remote", "upstream"]);
        assert_eq!(cli.remotes, ["origin", "upstream"]);
        assert!(!cli.remote_only);
        for args in [
            vec!["git-wipe", "--local-only", "--remote", "origin"],
            vec!["git-wipe", "--remote", "origin", "--local-only"],
        ] {
            assert!(Cli::try_parse_from(args).is_err());
        }
        assert!(Cli::try_parse_from(["git-wipe", "--remote"]).is_err());
    }

    #[test]
    fn no_option_is_enabled_by_default() {
        let cli = Cli::parse_from(["git-wipe"]);
        assert!(!cli.yes);
        assert!(!cli.force);
        assert!(!cli.dry_run);
        assert!(!cli.verbose);
        assert!(!cli.no_fetch);
        assert!(!cli.no_pull);
        assert!(!cli.local_only);
        assert!(!cli.remote_only);
        assert!(!cli.no_worktrees);
        assert!(!cli.delete_gone);
        assert!(cli.effort.is_none());
        assert!(!cli.json);
        assert!(!cli.effective_yes());
        assert!(cli.command.is_none());
    }

    #[test]
    fn cli_json_flag_implies_yes() {
        let cli = Cli::parse_from(["git-wipe", "--json"]);
        assert!(cli.json);
        assert!(!cli.yes);
        assert!(cli.effective_yes());
        // --json implies --yes, but never --force: forced removal of dirty
        // worktrees stays an explicit opt-in.
        assert!(!cli.force);
    }

    #[test]
    fn cli_effective_yes_follows_yes_flag() {
        let cli = Cli::parse_from(["git-wipe", "-y"]);
        assert!(!cli.json);
        assert!(cli.effective_yes());
    }

    #[test]
    fn short_and_long_flags_are_parsed() {
        let cli = Cli::parse_from([
            "git-wipe",
            "-y",
            "-f",
            "-n",
            "-v",
            "--no-fetch",
            "--local-only",
        ]);
        assert!(cli.yes);
        assert!(cli.force);
        assert!(cli.dry_run);
        assert!(cli.verbose);
        assert!(cli.no_fetch);
        assert!(cli.local_only);
        assert!(!cli.remote_only);
    }

    #[test]
    fn force_does_not_confirm_deletions() {
        assert!(Cli::parse_from(["git-wipe", "--force"]).force);
        assert!(Cli::parse_from(["git-wipe", "-f"]).force);
        // --force does not auto-confirm the main selection prompt.
        assert!(!Cli::parse_from(["git-wipe", "--force"]).effective_yes());
    }

    #[test]
    fn no_pull_leaves_the_fetch_enabled() {
        let cli = Cli::parse_from(["git-wipe", "--no-pull"]);
        assert!(cli.no_pull);
        assert!(!cli.no_fetch);
    }

    #[test]
    fn effort_accepts_the_lowest_and_highest_levels() {
        assert_eq!(
            Cli::parse_from(["git-wipe", "--effort", "1"]).effort,
            Some(1)
        );
        assert_eq!(
            Cli::parse_from(["git-wipe", "--effort", "3"]).effort,
            Some(3)
        );
    }

    #[test]
    fn cli_effort_rejects_out_of_range_levels() {
        assert!(Cli::try_parse_from(["git-wipe", "--effort", "0"]).is_err());
        assert!(Cli::try_parse_from(["git-wipe", "--effort", "4"]).is_err());
        assert!(Cli::try_parse_from(["git-wipe", "--effort", "max"]).is_err());
    }

    #[test]
    fn min_age_accepts_a_duration_and_is_unset_by_default() {
        let cli = Cli::parse_from(["git-wipe", "--min-age", "2h"]);
        assert_eq!(cli.min_age, Some("2h".parse().unwrap()));
        assert_eq!(Cli::parse_from(["git-wipe"]).min_age, None);
    }

    #[test]
    fn cli_min_age_rejects_garbage() {
        assert!(Cli::try_parse_from(["git-wipe", "--min-age", "soon"]).is_err());
        assert!(Cli::try_parse_from(["git-wipe", "--min-age", "5x"]).is_err());
    }

    #[test]
    fn min_size_accepts_a_size_and_is_unset_by_default() {
        let cli = Cli::parse_from(["git-wipe", "--min-size", "100M"]);
        assert_eq!(cli.min_size, Some("100M".parse().unwrap()));
        assert_eq!(Cli::parse_from(["git-wipe"]).min_size, None);
    }

    #[test]
    fn cli_min_size_rejects_garbage() {
        assert!(Cli::try_parse_from(["git-wipe", "--min-size", "soon"]).is_err());
        assert!(Cli::try_parse_from(["git-wipe", "--min-size", "5x"]).is_err());
    }

    #[test]
    fn cli_local_only_and_remote_only_conflict() {
        assert!(Cli::try_parse_from(["git-wipe", "--local-only"]).is_ok());
        assert!(Cli::try_parse_from(["git-wipe", "--remote-only"]).is_ok());
        assert!(Cli::try_parse_from(["git-wipe", "--local-only", "--remote-only"]).is_err());
    }

    #[test]
    fn cli_size_flag_defaults_to_false() {
        assert!(!Cli::parse_from(["git-wipe"]).size);
        assert!(Cli::parse_from(["git-wipe", "--size"]).size);
    }

    #[test]
    fn forge_accepts_an_optional_known_kind() {
        assert_eq!(Cli::parse_from(["git-wipe"]).forge, None);
        assert_eq!(
            Cli::parse_from(["git-wipe", "--forge"]).forge,
            Some(ForgeSetting::Auto)
        );
        assert_eq!(
            Cli::parse_from(["git-wipe", "--forge=gitlab"]).forge,
            Some(ForgeSetting::Kind(crate::forge::setting::ForgeKind::GitLab))
        );
        assert!(Cli::try_parse_from(["git-wipe", "--forge=svn"]).is_err());
    }

    #[test]
    fn cli_forge_flag_does_not_swallow_a_subcommand() {
        let cli = Cli::parse_from(["git-wipe", "--forge", "status"]);
        assert_eq!(cli.forge, Some(ForgeSetting::Auto));
        assert!(matches!(cli.command, Some(Command::Status { .. })));
        let mut cli = Cli::parse_from(["git-wipe", "status", "--forge"]);
        cli.resolve_analysis_args();
        assert_eq!(cli.forge, Some(ForgeSetting::Auto));
    }

    #[test]
    fn cli_no_forge_overrides_forge() {
        let cli = Cli::parse_from(["git-wipe", "--no-forge"]);
        assert!(cli.no_forge);
        let cli = Cli::parse_from(["git-wipe", "--forge", "--no-forge"]);
        assert!(cli.no_forge);
        assert_eq!(cli.forge, None);
        let cli = Cli::parse_from(["git-wipe", "--no-forge", "--forge"]);
        assert!(!cli.no_forge);
        assert_eq!(cli.forge, Some(ForgeSetting::Auto));
    }

    #[test]
    fn setup_is_a_root_command_instead_of_a_config_action() {
        let cli = Cli::parse_from(["git-wipe", "setup"]);
        assert!(matches!(cli.command, Some(Command::Setup)));
        assert!(Cli::try_parse_from(["git-wipe", "config", "setup"]).is_err());
    }

    #[test]
    fn config_actions_receive_their_key_and_value() {
        let cli = Cli::parse_from(["git-wipe", "config", "list"]);
        assert!(cli.command.is_some());
        match cli.command.unwrap() {
            Command::Config { action, .. } => match action {
                ConfigAction::List => {} // expected
                _ => panic!("Expected ConfigAction::List"),
            },
            other => panic!("Expected Command::Config, got {other:?}"),
        }

        let cli = Cli::parse_from(["git-wipe", "config", "set", "remote", "origin"]);
        match cli.command.unwrap() {
            Command::Config { action, .. } => match action {
                ConfigAction::Set { key, value } => {
                    assert_eq!(key, "remote");
                    assert_eq!(value, "origin");
                }
                _ => panic!("Expected ConfigAction::Set"),
            },
            other => panic!("Expected Command::Config, got {other:?}"),
        }

        let cli = Cli::parse_from(["git-wipe", "config", "add", "protected", "release/*"]);
        match cli.command.unwrap() {
            Command::Config { action, .. } => match action {
                ConfigAction::Add { key, value } => {
                    assert_eq!(key, "protected");
                    assert_eq!(value, "release/*");
                }
                _ => panic!("Expected ConfigAction::Add"),
            },
            other => panic!("Expected Command::Config, got {other:?}"),
        }
    }

    #[test]
    fn status_lists_unmerged_entries_by_default() {
        let cli = Cli::parse_from(["git-wipe", "status"]);
        match cli.command.unwrap() {
            Command::Status { merged, .. } => assert!(!merged),
            other => panic!("Expected Command::Status, got {other:?}"),
        }
    }

    #[test]
    fn list_is_an_alias_of_status() {
        let cli = Cli::parse_from(["git-wipe", "list"]);
        match cli.command.unwrap() {
            Command::Status { merged, .. } => assert!(!merged),
            other => panic!("Expected Command::Status, got {other:?}"),
        }
    }

    #[test]
    fn status_accepts_the_merged_filter() {
        let cli = Cli::parse_from(["git-wipe", "status", "--merged"]);
        match cli.command.unwrap() {
            Command::Status { merged, .. } => assert!(merged),
            other => panic!("Expected Command::Status, got {other:?}"),
        }
    }

    #[test]
    fn analysis_flags_are_accepted_after_status() {
        let mut cli = Cli::parse_from([
            "git-wipe",
            "status",
            "--effort",
            "3",
            "--jobs",
            "2",
            "--min-age",
            "2h",
            "--min-size",
            "100M",
            "--size",
            "--json",
            "--no-color",
        ]);
        cli.resolve_analysis_args();
        assert_eq!(cli.effort, Some(3));
        assert_eq!(cli.jobs, Some(2));
        assert_eq!(cli.min_age, Some("2h".parse().unwrap()));
        assert_eq!(cli.min_size, Some("100M".parse().unwrap()));
        assert!(cli.size);
        assert!(cli.json);
        assert_eq!(cli.color.choice(), ColorChoice::Never);
    }

    #[test]
    fn analysis_flags_are_accepted_before_status() {
        let cli = Cli::parse_from([
            "git-wipe",
            "--effort",
            "3",
            "--jobs",
            "2",
            "--min-age",
            "2h",
            "--min-size",
            "100M",
            "--size",
            "--json",
            "--no-color",
            "status",
        ]);
        assert_eq!(cli.effort, Some(3));
        assert_eq!(cli.jobs, Some(2));
        assert_eq!(cli.min_age, Some("2h".parse().unwrap()));
        assert_eq!(cli.min_size, Some("100M".parse().unwrap()));
        assert!(cli.size);
        assert!(cli.json);
        assert_eq!(cli.color.choice(), ColorChoice::Never);
    }

    #[test]
    fn status_arguments_override_root_scalars_and_pairs_and_append_selectors() {
        let mut cli = Cli::parse_from([
            "git-wipe",
            "--effort",
            "1",
            "--jobs",
            "2",
            "--no-forge",
            "--check-busy",
            "--forge-repo",
            "origin",
            "status",
            "--effort",
            "3",
            "--forge=gitlab",
            "--no-check-busy",
            "--forge-repo",
            "upstream",
        ]);
        cli.resolve_analysis_args();
        assert_eq!(cli.effort, Some(3));
        assert_eq!(cli.jobs, Some(2));
        assert_eq!(cli.forge_repo, ["origin", "upstream"]);
        assert_eq!(
            cli.forge,
            Some(ForgeSetting::Kind(crate::forge::setting::ForgeKind::GitLab))
        );
        assert!(!cli.no_forge);
        assert!(!cli.check_busy);
        assert!(cli.no_check_busy);

        let mut cli = Cli::parse_from(["git-wipe", "--forge", "status", "--no-forge"]);
        cli.resolve_analysis_args();
        assert_eq!(cli.forge, None);
        assert!(cli.no_forge);
    }

    #[test]
    fn the_environment_decides_on_color_unless_an_option_is_given() {
        for (args, expected) in [
            (vec!["git-wipe"], ColorChoice::Auto),
            (vec!["git-wipe", "--color"], ColorChoice::Always),
            (vec!["git-wipe", "status", "--no-color"], ColorChoice::Never),
        ] {
            assert_eq!(Cli::parse_from(args).color.choice(), expected);
        }
        assert!(Cli::try_parse_from(["git-wipe", "--color", "--no-color"]).is_err());
    }

    #[test]
    fn help_without_long_descriptions_has_no_blank_line_between_options() {
        for path in [
            vec!["setup"],
            vec!["config"],
            vec!["config", "list"],
            vec!["config", "set"],
            vec!["config", "get"],
        ] {
            let args = ["git-wipe"].into_iter().chain(path).chain(["--help"]);
            let help = Cli::try_parse_from(args).unwrap_err().to_string();
            let options = help.split_once("\nOptions:\n").unwrap().1;
            let (options, _) = options.split_once("\n\n").unwrap_or((options, ""));
            assert!(options.contains("--json"), "{help}");
            assert!(options.contains("--help"), "{help}");
        }
    }

    #[test]
    fn help_lines_are_wrapped_for_reading() {
        for args in [["git-wipe", "--help"], ["git-wipe", "-h"]] {
            let help = Cli::try_parse_from(args).unwrap_err().to_string();
            for line in help.lines() {
                assert!(line.chars().count() <= 100, "{line}");
            }
        }
    }
}
