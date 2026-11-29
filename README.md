<p align="center">
  <img src="https://raw.githubusercontent.com/noirbizarre/git-wipe/main/docs/images/logo.svg" alt="git-wipe" width="360">
</p>

<p align="center"><strong>Wipe out merged local branches and worktrees</strong></p>

<p align="center">
  <a href="https://github.com/noirbizarre/git-wipe/actions/workflows/ci.yaml" title="CI">
    <img src="https://github.com/noirbizarre/git-wipe/actions/workflows/ci.yaml/badge.svg" alt="CI">
  </a>
  <a href="https://codecov.io/gh/noirbizarre/git-wipe" title="Codecov">
    <img src="https://codecov.io/gh/noirbizarre/git-wipe/graph/badge.svg" alt="Codecov">
  </a>
  <a href="https://crates.io/crates/git-wipe" title="crates.io">
    <img src="https://img.shields.io/crates/v/git-wipe" alt="crates.io">
  </a>
  <a href="https://github.com/noirbizarre/git-wipe/releases/latest" title="Release">
    <img src="https://img.shields.io/github/v/release/noirbizarre/git-wipe" alt="Release">
  </a>
  <a href="https://aur.archlinux.org/packages/git-wipe-bin" title="AUR">
    <img src="https://img.shields.io/aur/version/git-wipe-bin" alt="AUR">
  </a>
  <a href="https://github.com/noirbizarre/git-wipe/blob/main/LICENSE" title="License">
    <img src="https://img.shields.io/github/license/noirbizarre/git-wipe" alt="License">
  </a>
</p>

---

# git-wipe

`git-wipe` provides the `git wipe` command: it detects branches merged
into your main branch(es) and offers to delete them -- both locally and on
configured remotes. It also handles orphaned worktree cleanup.

## Features

- Delete local and remote branches that have been merged
- Read-only inventory of branches and worktrees (`git wipe status`) -- no fetch, no prompts, no changes
- Worktree cleanup: unified prompt for branches with worktrees and orphaned worktrees
- Respects locked worktrees: skips removal with an informational message --
  unless the lock reason embeds a pid that is no longer running, in which
  case the stale lock is cleared automatically
- Min-age guard (`--min-age`): never removes a worktree changed too recently
- Worktree size reporting and a `--min-size` guard/filter (`--size` shows sizes without filtering)
- Glob pattern support for protected branches (e.g. `release/*`)
- Per-branch protection via git config (`branch.<name>.wipe-protected`)
- Ignore branch patterns entirely (`wipe.ignore`) -- never fetched, never analysed
- Multiple merge detection strategies (fast merge, rebase-aware via `git cherry`, tree SHA comparison, empty
  three-dot diff, patch-ID matching, simulated merge, squash-merge detection, and deleted-upstream detection)
- Tunable detection thoroughness with `--effort <1-3>` (speed vs accuracy)
- Optional, opt-in forge lookup (`--forge`): GitHub, GitLab, Gitea and Forgejo are asked whether a branch's
  pull/merge request was merged or closed, including squash and rebase merges -- networked, never on
  by default, and never fatal
- Parallel analysis (`--jobs`, defaults to the CPU count) with byte-identical results at any job count
- Automatic fast-forward of target branches before detection (with `--no-pull` to skip)
- Optional [worktrunk](https://worktrunk.dev) integration for worktree removal (triggers pre/post-remove hooks)
- Interactive setup wizard on first run
- JSON output (`--json`) for scripting and integration
- Configuration stored in git config (`[wipe]` section)
- Safety-first: `--force-with-lease` for remote deletions

## Installation

Homebrew:

```sh
brew install noirbizarre/tap/git-wipe
```

Arch Linux, from the AUR — prebuilt (`git-wipe-bin`), built from the
release source (`git-wipe`) or from `main` (`git-wipe-git`):

```sh
paru -S git-wipe-bin
```

From crates.io:

```sh
cargo install git-wipe
```

Or grab a prebuilt binary for your platform from the
[latest release](https://github.com/noirbizarre/git-wipe/releases/latest).

From a checkout:

```sh
cargo install --path .
```

The crate, the binary and the git subcommand all share one name: installing
`git-wipe` puts a `git-wipe` binary on your PATH, which git dispatches as
`git wipe`.

### Man pages and completions

Git rewrites `git wipe --help` into `git help wipe`, which runs `man git-wipe`.
That only works once the man page is installed — otherwise git reports
*"No manual entry for git-wipe"*. The Homebrew and AUR packages install the
pages and the shell completions for you; `cargo install` places the binary
alone, so with it they have to be installed separately.

From a checkout, `mise` installs the binary, the man pages and the zsh
completions in one go:

```sh
mise run setup
```

Prebuilt release archives (`git-wipe_<version>_<platform>.tar.gz`) ship them under
`share/man/man1/` and `share/*-completion*`, laid out as a prefix. Install by hand
with:

```sh
cp share/man/man1/*.1 ~/.local/share/man/man1/
```

Make sure that directory is on your `MANPATH` (most distributions add
`~/.local/share/man` automatically). Then:

```sh
git wipe --help   # full manual
man git-wipe-config-set
```

Without a man page installed, `git wipe -h` still prints the short help, and
`git-wipe --help` (with a dash, bypassing git's dispatch) prints the long one.

Completions are generated for bash, zsh, fish, elvish and PowerShell; drop the
relevant file into your shell's completion directory.

## Usage

Run `git wipe` with no arguments: it works interactively, showing what it found
and prompting before every destructive step.

In selection lists, use the arrow keys to navigate, Space to toggle an item,
and Enter to accept the checked items (including an empty selection). Type
directly to filter branch names by a case-insensitive substring (or paths for
orphan worktrees); checked items stay selected when hidden by the search.
PageUp/PageDown jump through these searchable lists without changing checked items.
Ctrl+A or Home inverts the entire
selection, including hidden items. Esc clears a search, or cancels when the search
is empty; Ctrl+C cancels immediately. A yellow `>` marks the focused row; checked
branches and checkboxes are green, while unchecked ones use the terminal's default
color. Worktree paths and status details appear as dim descriptions on the same
line as each branch, regardless of selection, and shorten to fit narrow terminals.
Accepted summaries show branch names only. Short remote lists do not enable search.

Confirmation prompts accept `y` or `n`, with Enter accepting the displayed
default; arrow keys move between the Yes/No buttons before Enter confirms.
Setup text fields are pre-filled and editable: erase the text to clear
an optional pattern list. Esc or Ctrl+C cancels setup without saving changes.

Fetch and pull progress updates in place on terminals: the heading changes from
a spinner to a completion marker, and each pending item becomes its result.
Redirected output and `--verbose` print only the final blocks, without animation
or repeated progress messages.

```sh
# Interactive mode (prompts for confirmation at each step)
git wipe

# Show what would be done, change nothing
git wipe --dry-run

# Unattended: auto-confirm everything
git wipe --yes

# Also delete branches whose upstream branch was deleted
git wipe -y --delete-gone

# Also force-remove selected dirty or busy worktrees
git wipe -y --force

# Opt out of live-process protection for this run
git wipe -y --no-check-busy

# Machine-readable output (implies --yes)
git wipe --json

# Look without touching: a read-only inventory (alias: git wipe list)
git wipe status
```

The rest of the flags tune scope (`--local-only`, `--no-worktrees`, …), merge
detection (`--effort`, `--jobs`) and worktree safety (`--min-age`). Rather than
repeat them
here, where they would drift, the complete reference is generated from the same
definition as the binary: run `git wipe -h` for the summary, or `man git-wipe`
for the full manual — see
[Man pages and completions](#man-pages-and-completions) above.

Busy-worktree protection is **enabled by default**. A live process whose current working directory
is in a worktree (including a subdirectory) keeps that worktree and its branch from being removed,
even with `--yes` or `--json`. The skip message identifies its PID and command name.
Explicit `--force` bypasses Busy, but other guards such as locks and age/size limits still apply.

`--check-busy` / `--no-check-busy` override `wipe.checkbusy`; when both flags occur, the last wins.
Disabling the check skips process-table scanning entirely, for cleanup and `status` alike.
Otherwise one snapshot is shared across all worktrees. Linux uses `/proc`; macOS/BSD use `lsof`
and bulk process metadata. If detection is unavailable, cleanup proceeds without the Busy guard.
Windows currently has no process-cwd detection, so the Busy guard does not fire there.
Interactive shells and git-wipe's own process ancestry are excluded so parked terminals do not pin
finished checkouts. Detection is best-effort: open files alone do not count, and processes starting
after the snapshot may be missed.

### Status

`git wipe status` (alias `git wipe list`) answers "what is lying around in this
repository?" without doing anything about it. It never fetches, never prompts
and never modifies a thing, so it is safe to run from a shell prompt, a hook or
a script — including in a repository git-wipe has never been configured in,
where it falls back to protecting `main` and `master` instead of starting the
setup wizard.

```console
$ git wipe status
BRANCH               PATH                 SIZE  AGE  STATUS
  blog-archive       ~/src/blog-archive   -     34w  merged,clean
  submit-to-registry ~/src/islamabad      -     30w  merged,dirty
  (detached)         ~/src/tree-sitter-x  -     29w  orphan,clean
* migrate-vfs        ~/src/slicc          -     2h   unmerged
  fix/typo           -                    -     3h   merged,gone
```

Sizing walks each worktree's directory tree, so by default `SIZE` is always
`-`: pass `--size` to compute and show it (or `--min-size`, which implies it):

```console
$ git wipe status --size
BRANCH               PATH                 SIZE    AGE  STATUS
  blog-archive       ~/src/blog-archive   160.7M  34w  merged,clean
  submit-to-registry ~/src/islamabad      116.1M  30w  merged,dirty
  (detached)         ~/src/tree-sitter-x  6.0M    29w  orphan,clean
* migrate-vfs        ~/src/slicc          2.8G    2h   unmerged
  fix/typo           -                    -       3h   merged,gone
```

One line per worktree, plus one per local branch that has no worktree, sorted
oldest first. The current branch is marked with `*`. A `-` in the `PATH` or
`SIZE` column means there is nothing to report (no worktree, or sizing was not
requested); `?` in `AGE` means the age could not be established.

The listing goes to stdout so it can be piped and grepped; warnings and the
detection spinner go to stderr.

Statuses combine, and are rendered most-actionable first:

| Status | Meaning |
| --- | --- |
| `orphan` | The worktree has no live branch: its branch ref is gone, or it is detached |
| `locked` | The worktree is locked (`git worktree lock`) |
| `busy` | A live process has its cwd in this worktree; informational, never hides the row |
| `merged` | Detected as merged into a protected branch, using the same strategies as a wipe run |
| `pr-merged` | Merged according to the forge (only with `--forge`); shown in place of `merged` |
| `pr-closed` | Closed without merging according to the forge (only with `--forge`); eligible for the same cleanup as `pr-merged` |
| `gone` | The configured upstream no longer exists |
| `unmerged` | Holds commits absent from every merge target |
| `dirty` | The working tree has uncommitted changes beyond ignored lock files and session markers |
| `clean` | The working tree has no changes beyond ignored lock files and session markers |

`merged` (or `pr-merged`/`pr-closed`) and `unmerged` are exclusive, as are `clean` and
`dirty`. `--merged` keeps Git-merged, `pr-merged` and `pr-closed` entries. A branch
without a worktree gets neither `clean` nor `dirty` — there is no working tree
to inspect.

Three filters narrow the listing:

- `--merged` keeps only entries detected as merged.
- `--min-age <DURATION>` keeps only entries at least that old. Note the
  difference from a wipe run, where `--min-age` is a *safety guard* on worktree
  removal: here it is a *display filter*, and the configured `wipe.minage` is
  deliberately not inherited so a safety setting cannot silently truncate the
  inventory. Entries whose age could not be established are always kept.
- `--min-size <SIZE>` keeps only entries at least that large, with the same
  guard-vs-filter distinction as `--min-age`: `wipe.minsize` is not inherited,
  and entries with no known size are always kept. Only worktree rows have a
  size; branch-only rows never do.

Pass `--size` to compute and show sizes without filtering anything (implied by
a non-zero `--min-size`).

Three caveats worth knowing:

- Because `status` never fetches, `gone` reflects the remote-tracking refs as
  they are on disk, and is only as fresh as your last `git fetch --prune`. A
  warning says so whenever a `gone` entry is reported.
- Merge detection is the slow part, and honours `--effort` and `--jobs` exactly
  as a wipe run does, so the two always agree on what "merged" means. Use
  `--effort 1` for a fast, ancestor-only answer.
- Sizing walks each worktree's directory tree, which can be slow for a large
  `node_modules` or `target`. It is therefore skipped entirely unless
  `--min-size` or `--size` is given, so a plain `git wipe status` stays cheap
  enough for a shell prompt or a hook.

Branches matched by `wipe.ignore` are not listed: git-wipe treats them as
non-existent everywhere else.

`--json` emits the same inventory as a document (see below), and `--no-color`
disables ANSI styling in every command.

### JSON output

`--json` prints a single JSON document describing everything that was detected
and done. Human-readable logs are suppressed; stdout carries the document alone,
so it is safe to pipe. The document is pretty-printed with colors on supported
terminals and compact and uncolored when piped or redirected. `NO_COLOR` or
`--no-color` disables colors without changing the layout.

```sh
git wipe --json | jq '.summary'
git wipe --json --dry-run | jq '.local.branches[] | select(.reason == "gone")'
git wipe config list --json | jq '.protected'
```

Because prompts would hang a non-interactive caller, `--json` implies `--yes`:
deleted-upstream branches stay opt-in behind `--delete-gone`, forced removal of
dirty worktrees stays opt-in behind `--force`, and a repository
that has never been configured is an error rather than a setup wizard (run
`git wipe` once interactively first).

| Field | Description |
| --- | --- |
| `version` | Schema version, currently `1` |
| `status` | `success` or `error` |
| `dry_run` | Whether `--dry-run` was in effect |
| `effort` | The effective merge-detection level (`1`-`3`) |
| `min_age` | The effective minimum worktree age, e.g. `"0s"` or `"2h"` |
| `forge` | The effective forge setting: `"false"`, `"true"` (auto-detect) or a forge name |
| `jobs` | The effective number of concurrent git probes used during analysis |
| `fetch` | Phase 1: per-remote fetch/prune outcome, with `skipped` set under `--no-fetch` |
| `pull` | Phase 2: per-branch fast-forward outcome, with `skipped` set under `--no-pull` |
| `local` | Phase 3: `merged`/`gone` candidates (`pr_merged` and `pr_closed` list the forge-confirmed subsets), plus per-branch and per-worktree outcomes; `skipped` is set under `--remote-only` |
| `remotes_skipped` | Whether `--local-only` or the configured no-remote preference skipped phase 4 |
| `remotes` | Phase 4: cleanup candidates (and the `pr_merged`/`pr_closed` subsets) and deletion outcome per remote |
| `warnings` | Non-fatal messages surfaced during the run |
| `errors` | Failed operations, each with `action`, `target`, `kind` (`network`, `auth`, `other`) and `message` |
| `summary` | `local_branches_deleted`, `remote_branches_deleted`, `worktrees_removed`, `errors`, `freed_kb` (bytes freed by removed worktrees, in kibibytes; zero unless `--min-size`/`--size` was given) |

Each local and remote branch entry carries a `reason`: `merged`, `gone`,
`pr-merged` or `pr-closed` (see [Forge detection](#forge-detection)). The historical
`merged` candidate arrays include Git-detected merges and both kinds of
forge-confirmed candidates; `pr_merged` and `pr_closed` distinguish the latter.
For example, a closed request can appear as
`{"branch":"feature/abandoned","reason":"pr-closed","selected":true,"status":"dry_run"}`
in `local.branches`, with `"feature/abandoned"` in `local.pr_closed`.

Item statuses are `updated`, `deleted`, `removed`, `skipped`, `locked`, `busy`,
`too_young`, `too_small`, `failed` or `dry_run`. A fatal error still yields a
document (with `status: "error"`) and a non-zero exit code. Worktree entries
also carry `size_kb` (kibibytes), present only when sizing was requested.

Each entry in `local.worktrees` also carries an optional `stale_lock` field
(`pid`, `reason`, `action`: `unlocked` or `would_unlock`), present whenever
that worktree's lock was found stale and cleared -- regardless of its
eventual `status`, which reflects whatever happened next (`removed`,
`skipped`, `dry_run`, `failed`).

`git wipe status --json` shares the same versioned schema, but carries no
action or outcome field — `status` never acts:

```sh
git wipe status --json | jq '.entries[] | select(.status | index("merged"))'
git wipe status --json | jq -r '.entries[] | select(.age_seconds > 2592000) | .branch'
```

| Field | Description |
| --- | --- |
| `version` | Schema version, currently `1` |
| `status` | `success` or `error` |
| `entries` | The inventory, oldest first |
| `warnings` | Non-fatal messages, e.g. stale deleted-upstream detection |
| `errors` | Failed operations, same shape as above |

Each entry has:

| Field | Description |
| --- | --- |
| `kind` | `worktree`, `orphan` or `branch` (a branch with no worktree) |
| `branch` | Branch name; absent for a detached-HEAD worktree |
| `path` | Absolute worktree path; absent for a branch with no worktree |
| `age_seconds` | Age in seconds, or `null` when it could not be established |
| `size_kb` | Size in kibibytes, or `null` when not computed (needs `--min-size`/`--size`) or the row has no worktree |
| `status` | The statuses that apply, in the order the `STATUS` column renders them |
| `current` | Whether it is checked out in the worktree the command ran from |
| `protected` | Whether a protected pattern matches it |

### Configuration management

Run `git wipe setup` to start or re-run the interactive setup wizard. It starts
from the current values: press Enter at every step to keep the configuration unchanged.

`git wipe config` reads and writes the `[wipe]` settings described in
[Configuration](#configuration) below:

```sh
# Display current configuration
git wipe config list

# Set a configuration value directly (the value is validated, and unknown
# keys are refused)
git wipe config set worktrunk false

# Disable process-table scanning (set true to enable it again)
git wipe config set checkbusy false

# Add a protected branch pattern
git wipe config add-protected 'release/*'

# Ignore a single branch
git wipe config ignore experiment
```

Each of these has a counterpart: `add-`/`remove-` pairs for the `protected`,
`ignore` and `remote` patterns, and `protect`/`unprotect`, `ignore`/`unignore`
for individual branches. `git wipe config -h` lists them all, and each has its
own man page (`man git-wipe-config-set`).

With `--json`, successful configuration edits emit one acknowledgement with
`status: "success"`, `action` (the subcommand), `target` (the key, pattern,
remote, or branch), and `value` (the new value for `set`, otherwise `null`).
Configuration listing retains its inventory schema. Interactive setup requires
a terminal and cannot run with `--json`.

Fatal status errors retain the status inventory schema with empty `entries`.
Fatal cleanup errors preserve requested settings; settings that could not be
resolved are `null`. Configuration errors contain `version`, `status: "error"`,
`action`, `target`, and `errors` instead of a cleanup report.

## Configuration

> [!IMPORTANT]
> This project was called `git-synchronizer` and its command was `git sync`,
> which stored its settings in a `[sync]` section. Nothing is read from `[sync]`
> any more, and there is no automatic migration: a repository configured under
> the old name reads as unconfigured and drops you into the setup wizard.
>
> To carry an existing configuration over, rename the section and the
> per-branch flags:
>
> ```sh
> git config --get-regexp '^sync\.'                  # what you have
> git config --get-regexp '^branch\..*\.sync-'       # and the per-branch flags
> ```
>
> then re-enter them under `wipe.*` / `branch.<name>.wipe-*`, or edit
> `.git/config` directly and change `[sync]` to `[wipe]`, `sync-protected` to
> `wipe-protected` and `sync-ignored` to `wipe-ignored`.

Configuration is read from the `[wipe]` section of your git config at any
scope (local, global or system). Every `git wipe config` subcommand **writes**
to the repository-local `.git/config`:

```ini
[wipe]
    protected = main
    protected = master
    protected = release/*
    ignore = wip/*
    remote = origin
    worktrunk = true
    effort = 3
    minage = 2h
    minsize = 100M
    jobs = 8
    forge = true
```

| Key | Type | Description |
|-----|------|-------------|
| `protected` | multi-value | Glob patterns for branches that should never be deleted |
| `ignore` | multi-value | Glob patterns for branches git-wipe ignores entirely |
| `remote` | multi-value | Remotes to fetch and, unless disabled, delete branches from (omit for all remotes) |
| `noRemote` | bool | Disable remote-deletion proposals without disabling fetching or local cleanup. Defaults to `false`; repeatable `--remote <NAME>` overrides it for one run |
| `forgeRepo` | multi-value | Remote names or repository URLs to query for merged or closed requests. Omit to infer from protected branches' tracking remotes; repeat `--forge-repo` to override the list |
| `worktrunk` | bool (`true`/`false`, `yes`/`no`, `on`/`off`, `1`/`0`) | Enable/disable [worktrunk](https://worktrunk.dev) for worktree removal. When omitted, auto-detects (see below) |
| `ignorelocks` | bool | Ignore dependency lock-file changes when classifying dirtiness. Defaults to `true`; `--no-ignore-locks` disables it for cleanup and `status` |
| `checkbusy` | bool | Protect worktrees used by live processes and show `busy` in `status`. Defaults to `true`; `--check-busy` / `--no-check-busy` override it |
| `effort` | `1`-`3` | How thorough merge detection should be. Defaults to `2`; `--effort` overrides it |
| `minage` | duration | Minimum age a worktree must have before it may be removed, e.g. `30s`, `2h`, `7d`. Defaults to `0s` (no guard); `--min-age` overrides it |
| `minsize` | size | Minimum on-disk size a worktree must have before it may be removed, e.g. `512B`, `100K`, `100M`, `2G`. Defaults to `0B` (no guard); `--min-size` overrides it |
| `jobs` | integer >= 1 | How many read-only git probes analysis may run at once. Defaults to the CPU count; `--jobs` overrides it, `--verbose` forces `1` |
| `forge` | `true`, `false` or a forge name | Ask the forge about merged or closed pull/merge requests before trying git (see [Forge detection](#forge-detection)). `true` (also `on`, `yes`, `1`, `auto`) identifies the forge from each remote URL; `false` (also `off`, `no`, `0`) disables it; `github`, `gitlab`, `gitea`, `forgejo` (or its alias `codeberg`) forces a kind for self-hosted instances whose host name does not give it away. Off when omitted; `--forge` enables it and `--no-forge` disables it |

### Dependency lock files and session markers

By default, dependency lock-file churn alone does not make a worktree dirty. Cleanup and `status`
use this built-in list of exact, case-sensitive filenames, matched at any directory depth:

```text
package-lock.json  npm-shrinkwrap.json  yarn.lock       pnpm-lock.yaml
bun.lockb          bun.lock             composer.lock   Gemfile.lock
Cargo.lock         poetry.lock          uv.lock         Pipfile.lock
go.sum             flake.lock           gradle.lockfile packages.lock.json
mise.lock
```

This is a filename list, not a glob list: `notes.lock` and `Cargo.lock.backup` still count as real changes.
Staged, unstaged, deleted and untracked lock files are ignored. Any other edit keeps the worktree dirty;
conflicts and submodule changes always count. Renames must have ignorable filenames at both ends.
The `.qwen-session` agent session marker is always ignored, even when lock-file filtering is disabled.

An otherwise eligible worktree containing only ignored changes can be removed without `--force`;
those changes are discarded along with the worktree. Other guards, including `--min-age`, still apply.
Lock-file and session-marker mtimes still contribute to the worktree's age.

```sh
# Count dependency lock changes as dirty for this invocation
git wipe --no-ignore-locks
git wipe status --no-ignore-locks

# Store the preference (accepts the usual Git boolean spellings)
git wipe config set ignorelocks false
# Equivalent: git config wipe.ignorelocks false

# Restore the default
git wipe config unset ignorelocks
```

Precedence is CLI, then `wipe.ignorelocks` in Git configuration, then the enabled default.
The setting is a boolean; it does not customize the built-in filename list.

### Remote deletion preferences

Remote selection authorizes deleting branches **on the remote repositories**, not just local remote-tracking refs.
Selecting no remotes during setup stores `wipe.noRemote=true`, so remote deletion is never proposed.
Setup without any available remotes also disables remote deletion, including for remotes added later.

```sh
# Disable remote deletion globally
git config --global wipe.noRemote true

# Disable or enable it for this repository
git wipe config set noRemote true
git wipe config set noRemote false

# Override the preference for one run, still cleaning local branches and worktrees
git wipe --remote origin
git wipe --remote origin --remote upstream

# Only delete remote branches for this run
git wipe --remote-only --remote origin
```

`--remote` replaces the deletion destinations for that run, even when `wipe.remote` is configured.
It does not change fetching: fetch/prune still uses `wipe.remote`, or all remotes when it is absent.
`--local-only` conflicts with `--remote`. With remote deletion disabled, `--remote-only` requires an explicit
`--remote <NAME>`; it does not implicitly enable deletion on all remotes.

Choosing remotes in setup, `config add-remote`, and `config set remote` explicitly enable remote deletion locally,
overriding a global disable. Removing entries from the remote list does not disable deletion; use `noRemote true`.
Existing configurations without `noRemote` keep their previous deletion behavior.

Any inherited `[wipe]` setting counts as configuration and bypasses first-run setup.
Setting only global `noRemote` does not configure protected branches: run `git wipe setup` in each repository
to choose protection and deletion preferences. Multi-value remote settings accumulate across Git config scopes;
`--remote` replaces the whole deletion list for a single invocation.

When `worktrunk` is unset, git-wipe enables it only if the repository has a
`[worktrunk]` config section **and** `wt` is on `$PATH`; it then asks once per
run before using it, and enables it without asking under `--yes`. If either
condition is missing, worktrunk is not used.

Individual branches can also be protected via the standard `[branch]`
config namespace:

```ini
[branch "develop"]
    wipe-protected = true
```

A per-branch protected branch is excluded from deletion candidates and also
serves as a merge target (branches merged into it are flagged for cleanup).

### Ignored branches

Ignored branches are invisible to git-wipe: they are never fetched, never
become merge targets, never appear as deletion candidates, and their worktrees
are left alone. Use them for branches git-wipe has no business touching, such
as long-lived spikes or vendor branches.

Patterns go in `wipe.ignore`, and individual branches can carry the flag
directly:

```ini
[branch "experiment"]
    wipe-ignored = true
```

**Ignoring takes precedence over protection.** A branch matching both
`wipe.protected` and `wipe.ignore` is ignored, which also means it is *not*
used as a merge target.

Exclusion at fetch time is implemented with negative refspecs
(`^refs/heads/wip/*`), which require **git 2.29 or later** and understand a
single `*` wildcard only. Richer glob patterns (`?`, character classes,
alternates) are still fetched, then filtered out by the same matcher used
everywhere else. Note that when at least one ignore pattern is expressible as a
refspec (a single `*` and no other metacharacters), the fetch uses an explicit
refspec and therefore bypasses a custom `remote.<name>.fetch` setting. With only
richer patterns, the default fetch — and your custom refspec — is left intact.

Pruning behaves like `git fetch --prune` either way: a negative refspec would
otherwise shield an ignored branch from pruning, so in that case a follow-up
`git remote prune <remote>` (a ref listing, no object transfer) removes the
`<remote>/<branch>` tracking ref of any ignored branch deleted upstream. If
only that follow-up fails, the fetch still counts and a warning is reported.

### Forge detection

Squash and rebase merges rewrite history, so a merged branch is not an ancestor
of the target and git can only guess at it. The forge knows exactly. With
`--forge` (or `wipe.forge`), git-wipe asks it **first**: a branch whose
pull/merge request was merged is reported as `pr-merged`, or `pr-closed` if it
was closed without merging. Only the branches the forge could not settle go
through the offline strategies. That is usually
cheaper than the effort 3 strategies, and it is the only exact answer when a
squash was amended in review or merged after a conflict resolution.

Closed requests qualify for the same cleanup as merged requests on every supported
forge, even when their commits were never merged. Their local and remote branches
and associated worktrees are preselected in the same way; `--yes` accepts them.
The usual branch protection and worktree safeguards still apply.

```sh
# One run
git wipe --forge

# Always, for this repository
git wipe config set forge true

# A self-hosted instance whose host name gives nothing away
git wipe config set forge gitea

# Back to offline for one run
git wipe --no-forge
```

`--forge` takes an optional kind with an equals sign (`--forge=gitlab`).

| Forge | Detected from | API |
| --- | --- | --- |
| GitHub, GitHub Enterprise Server | `github.com`, hosts containing `github` | GraphQL |
| GitLab, self-managed | `gitlab.com`, hosts containing `gitlab` | GraphQL |
| Gitea | hosts containing `gitea` | REST |
| Forgejo, Codeberg | `codeberg.org`, hosts containing `forgejo` | REST |

By default, git-wipe queries the repositories tracked by your **protected local
branches**. For example, if protected `main` tracks `upstream/main`, PRs/MRs are
looked up in `upstream`, even when feature branches live on your fork at
`origin`. Several protected branches can select several repositories; duplicate
repositories are queried only once. Ignored branches do not contribute targets.
Tracking configuration is enough; a missing remote-tracking ref does not prevent
selection.

If no protected branch tracks a supported forge remote, git-wipe selects the
first supported remote in this order: `upstream`, `origin`, then other remote
names alphabetically. This selection is independent of `wipe.remote`, which
controls cleanup remotes. Remote branches on a fork can be confirmed merged by
the upstream forge, while deletion still targets the fork.

Override inference with remote names or repository URLs (https, `ssh://` and
`user@host:path` forms):

```sh
# One or several destinations for one run (also supported by status)
git wipe --forge --forge-repo upstream --forge-repo https://github.com/team/other.git
git wipe status --forge --forge-repo https://gitlab.com/group/subgroup/project.git

# Persist a list; set replaces the list, add/remove edit individual entries
git wipe config set forgeRepo upstream
git wipe config add-forge-repo https://gitlab.com/group/project.git
git wipe config remove-forge-repo https://gitlab.com/group/project.git
```

A CLI selector list replaces the entire configured list. Selectors alone do not
enable forge access, and `--no-forge` disables it as usual. Invalid explicit
selectors are reported as configuration errors; they do not trigger inference.

The forge is identified from each selected repository URL without network
access. An unrecognised host needs `wipe.forge` or `--forge=<kind>` to name its
provider. git-wipe speaks to the forge API itself: no `gh`, `glab` or any other
CLI is needed.

**It is networked, and opt-in.** Enabling it sends the names of your candidate
branches (never protected or ignored ones) to the remote forge. Local analysis
excludes the current branch; remote analysis may query its remote-tracking
counterpart. It is never on by default.

**Authentication** comes from the environment only; tokens are never read from
or written to git config.

| Forge | Variables | Without a token |
| --- | --- | --- |
| GitHub | `GITHUB_TOKEN`, `GH_TOKEN` (`GH_ENTERPRISE_TOKEN` or `GITHUB_ENTERPRISE_TOKEN` for Enterprise Server) | Not possible: the GraphQL API requires one |
| GitLab | `GITLAB_TOKEN`, `GL_TOKEN` | Public projects only |
| Gitea, Forgejo | `GITEA_TOKEN`, `FORGEJO_TOKEN` | Public repositories only |

A token only needs read access to pull/merge requests. GitHub tokens are never
offered to a host other than `github.com`, except through the Enterprise
variables.

**A branch only counts as `pr-merged` or `pr-closed` if the pull/merge request ended exactly at
the branch's current tip.** A branch name reused after a merge or closure, or advanced
since, is not reported, and git judges it as usual.
Among retrieved requests, when both a merged and a closed request match the
current tip, `pr-merged` wins. Any retrieved matching finished request qualifies;
another open request does not veto it.

**Forge API failures never make a run fail.** Whatever it cannot answer is left to the
offline strategies, which behave exactly as without `--forge`:

- *Resolved*: the request was merged or closed at the tip; the branch is
  `pr-merged` or `pr-closed` respectively.
- *Not found*: no merged or closed request, or one ending elsewhere; git decides.
- *Unsupported*: no usable repository can be inferred; git decides, with one
  warning suggesting an explicit selector.
- *Unavailable*: network error, rejected or missing credentials, timeout (5s to
  connect, 20s per request), server error; one warning per repository naming the
  cause, then git decides.

Requests are batched (about 40 branches per GitHub request, 50 per GitLab
request, with separate paginated merged and closed scans on GitLab), so a run
costs a handful of calls rather than one per branch. GitHub inspects up to 20
merged and 20 closed-unmerged requests per branch, with separate limits so closed
requests do not displace merged evidence. Gitea
and Forgejo have no branch filter, so their 500 most recently updated closed
pull requests are searched; branches older than that fall back to git.

### First run

On first run (when no `[wipe]` config section exists), an interactive
setup wizard runs automatically:

1. Auto-detects local branches and pre-selects well-known ones (`main`, `master`, `develop`, `development`)
2. Asks for additional protected patterns (e.g. `release/*`)
3. Asks for branch patterns to ignore entirely (e.g. `wip/*`)
4. Lists available remotes and asks which remote repositories to delete branches from; selecting none disables
   remote deletion while keeping fetching and local cleanup
5. If [worktrunk](https://worktrunk.dev) (`wt`) is detected on `$PATH`, asks whether to use it for worktree removal
6. If a remote points at a known forge (GitHub, GitLab, Gitea or Forgejo, recognised from its URL alone, with no
   network access), asks whether to enable [forge detection](#forge-detection). With remotes on different forges,
   the question names each remote and its forge. Declining, or having no recognisable forge, keeps the offline
   behaviour; `git wipe setup` reruns the wizard at any time

When re-run on an already configured repository, every step is pre-filled from
the current settings (protected branches and patterns, ignored patterns,
remotes, worktrunk and forge), so pressing Enter at each step saves the same
configuration. Settings the wizard does not ask about (`effort`, `minage`,
`minsize`, `jobs`, `ignorelocks`) are kept as they are.

## How it works

The cleanup runs in four sequential phases, each of which can be skipped via
CLI flags:

1. **Fetch & prune remotes** -- runs `git fetch --prune <remote>` for each
   configured remote (every remote when `wipe.remote` is unset), pruning
   deleted remote-tracking branches. Skipped with `--no-fetch`.

2. **Pull / fast-forward target branches** -- fast-forwards each protected
   branch to its remote-tracking upstream so that merge detection operates on
   up-to-date refs. The strategy varies depending on the branch state:
   - *Current branch*: `git pull --ff-only` in the working directory.
   - *Checked out in another worktree*: `git pull --ff-only` run from that
     worktree directory (works with both plain git and worktrunk-managed
     worktrees).
   - *Not checked out*: `git fetch <remote> <ref>:<branch>` to update the
     local ref without any checkout.

   Branches without upstream tracking info are silently skipped. If a
   fast-forward fails (e.g. the branch has diverged), a warning is printed
   and the remaining branches are still processed.
   Skipped with `--no-pull`.

3. **Delete merged local branches & clean worktrees** -- identifies branches
   merged into any protected branch (both glob-pattern and per-branch
   protected) using several complementary strategies, applied from cheapest to
   most expensive and stopping as soon as one matches. How many of them run is
   controlled by `--effort` (or `wipe.effort`), each level including the
   previous ones. The same levels drive remote-branch detection in step 4.
   With `--forge`, [the forge](#forge-detection) is asked before any of them,
   and they only judge what it leaves undecided:

   Effort 1 (fastest):

   - *Standard detection*: `git branch --merged <target>` catches fast-forward
     and regular merges.

   Effort 2 (default):

   - *Rebase-aware detection*: `git cherry <target> <branch>` catches
     rebased branches by checking whether every commit has already been
     applied upstream.
   - *Tree SHA comparison*: compares `git rev-parse <ref>^{tree}` between
     the target and branch -- the cheapest content-equality check.
   - *Empty three-dot diff*: `git diff --quiet <target>...<branch>` catches
     branches whose own commits net out to no content change relative to their
     fork point (a commit and its revert, a pure history rewrite, a branch
     created but never meaningfully advanced).

   Effort 3 (most thorough, noticeably slower):

   - *Patch-ID matching*: compares `git patch-id --stable` fingerprints of the
     branch's commits against those recently applied on the target, catching
     branches re-applied under different SHAs (rebase + reword, partial
     cherry-pick, history rewrite).
   - *Simulated merge*: `git merge-tree --write-tree <target> <branch>` --
     if merging the branch would produce exactly the target's current tree,
     the branch adds nothing. Handles squash merges even after the target has
     advanced with unrelated changes. Requires git 2.38 or later; on older
     versions this strategy fails with a warning and the others still run.
   - *Squash-merge detection*: compares the patch-ID of the branch's combined
     diff against the target's recent commits, catching multi-commit branches
     collapsed into a single squash commit.

   Deleted-upstream detection (below) is independent of the effort level and
   always runs.

   Every one of these probes is a separate `git` process, and they are
   independent of one another, so git-wipe runs up to `--jobs` of them at a
   time (defaulting to the CPU count). This is a wall-clock optimisation only:
   each detection pass collects its verdicts before acting on any of them, so
   the candidate list, the warnings and their order are identical at any job
   count. `--jobs 1` restores strictly serial execution, and `--verbose`
   forces it so the echoed commands stay in the order they ran.

   Only read-only inspection is parallelised. Fetching, pulling, deleting
   branches and removing worktrees always run one at a time: concurrent
   writers to the same repository corrupt its state.

   Per-branch protected branches also serve as merge targets, so branches
   merged into them are detected as candidates too.

   In addition, branches whose **upstream tracking branch no longer exists**
   are reported as a separate category. This is the footprint left by a merged
   pull request whose remote branch was deleted, and it is often the only
   remaining signal for branches squash-merged into a target that has since
   advanced far enough for the content-based strategies above to lose the
   trail. Because a deleted upstream does *not* prove the branch was merged
   (someone may simply have deleted an unmerged remote branch), these entries
   are never auto-selected by `--yes` unless you also pass `--delete-gone`
   (in the interactive multiselect, see below for what is pre-checked). Detection requires up-to-date
   remote-tracking refs, so it only runs after a successful `fetch --prune`,
   or in `--dry-run` where a warning notes the results may be stale. `git wipe
   status` never fetches: it reports `gone` from the refs as they are on disk,
   with the same staleness warning.

   All cleanup items are presented in a **single unified multiselect**:
   merged branches (with their worktree path shown when applicable), branches
   with a deleted upstream, and orphan worktrees (worktrees whose branch no
   longer exists locally). Orphan worktrees default to unselected.
   Without a forge, merged and deleted-upstream branches default to selected,
   except those whose worktree has meaningful uncommitted changes (see
   [lock-file exclusions](#dependency-lock-files-and-session-markers)). When the forge is
   consulted and answers, it is the authority: only `pr-merged` and `pr-closed` branches
   default to selected (locally and on remotes), and branches found by git
   alone are listed unchecked. If the forge cannot be reached, the
   no-forge rules apply.

   Two cases are handled outside that multiselect. Worktrees that are dirty
   (uncommitted or untracked changes) are collected into a **second
   multiselect** for forced removal, defaulting to unselected;
   anything left unselected there is skipped entirely, with neither the
   worktree removed nor the branch deleted. `--force` drives this prompt and
   nothing else: interactively it pre-selects every entry (each can still be
   unchecked), and under `--yes` it force-removes them all without prompting.
   `--yes` on its own — including via `--json` — skips them, so a
   non-interactive run preserves authored changes while discarding ignored lock-file churn and session markers.
   Separately, a selected branch whose
   worktree is clean but whose commits are unreachable from any merge target
   is force-deleted automatically, with an informational line rather than a
   prompt. That check only runs when worktrunk is enabled; a dirty worktree
   that also holds such commits is listed in the forced-removal prompt with a
   `dirty + unmerged commits` hint.

   For selected branches that have worktrees, the worktree is removed first,
   then the branch is deleted with `git branch -D` after selection and the
   applicable safeguards. Git-detected or forge-confirmed merges have merge
   evidence; closed-unmerged requests and deleted-upstream candidates may
   contain commits absent from every protected target.
   Selected orphan worktrees are also removed in the same pass. When
   [worktrunk](https://worktrunk.dev) is enabled (via `--worktrunk` flag,
   `wipe.worktrunk` config, or auto-detection), removal is delegated to
   `wt remove` so that pre/post-remove hooks are triggered. Otherwise falls
   back to `git worktree remove`.

   Locked worktrees (via `git worktree lock`) are automatically skipped with
   an informational message -- this also prevents their branch from being
   deleted, since git refuses to delete a branch checked out in any worktree.
   The exception is a **stale** lock: when the lock reason embeds a pid (a
   `pid` token, e.g. `pid=1234` or `pid: 1234`) and that process is confirmed
   to no longer be running, git-wipe runs `git worktree unlock` and proceeds
   as if the worktree had never been locked -- this recovers worktrees left
   behind by a tool that locked one for the duration of a session and then
   crashed, was killed, or never got to unlock it. When the pid is still
   running, the skip message names it instead of the raw reason; when no pid
   can be found in the reason, or its liveness cannot be determined, the
   worktree is skipped as before. `--dry-run` never unlocks -- it reports the
   intent instead, and the run continues as if it had.
   Worktrees changed less than `--min-age` ago (or `wipe.minage`) are skipped
   the same way. Age is measured from the time of the last real change: the
   newest mtime among tracked and untracked-but-not-ignored files, or the
   committer date of `HEAD`, whichever is more recent. Gitignored churn
   (`target/`, `node_modules/`, build output) does not count, so a build or
   an install cannot make an old worktree look fresh; and a worktree just
   created from a stale default branch is not treated as old, since its
   freshly checked-out files still count as recent. The guard is disabled by
   default (`0s`).
   Skipped with `--remote-only`. Worktree cleanup is skipped with
   `--no-worktrees`.

4. **Delete merged remote branches** -- for each configured remote, identifies
   merged remote-tracking branches. The user selects which to delete, and they
   are removed with `git push --delete --force-with-lease` for safety.

   Remote detection runs the **same strategies at the same effort levels** as
   step 3, so squash- and rebase-merged remote branches are reported too. The
   one deliberate difference: the content-based strategies compare against the
   **remote-tracking** counterparts of the protected branches (`origin/main`),
   not their local ones. A branch merged into a local `main` you have not
   pushed yet is still live on the remote and is not offered for deletion
   there. Which branches are protected or ignored is still read from your local
   configuration.
   Skipped with `--local-only` or `wipe.noRemote=true`. Repeat `--remote <NAME>` to override the configured
   deletion destinations and enable remote deletion for that invocation.

`git wipe status` reuses the phase-3 detection alone, and skips phases 1, 2 and
4 entirely — that is what makes it read-only.

```mermaid
flowchart TD
    Start([git wipe]) --> LoadConfig[Load configuration]
    LoadConfig --> FirstRun{First run?}
    FirstRun -- Yes --> Setup[Interactive setup wizard]
    Setup --> FetchCheck
    FirstRun -- No --> FetchCheck

    FetchCheck{--no-fetch?}
    FetchCheck -- No --> Fetch[Fetch & prune remotes]
    Fetch --> PullCheck
    FetchCheck -- Yes --> PullCheck

    PullCheck{--no-pull?}
    PullCheck -- No --> Pull[Fast-forward target branches]
    Pull --> PullCurrent[Current branch:\ngit pull --ff-only]
    Pull --> PullWT[In worktree:\ngit pull --ff-only from that worktree]
    Pull --> PullFetch[Not checked out:\ngit fetch remote ref:branch]
    PullCurrent --> LocalCheck
    PullWT --> LocalCheck
    PullFetch --> LocalCheck
    PullCheck -- Yes --> LocalCheck

    LocalCheck{--remote-only?}
    LocalCheck -- No --> FindLocal[Find merged local branches\n+ orphan worktrees]
    FindLocal --> ForgeAsk["Forge lookup, first\nPR/MR merged or closed at the tip\n(--forge, networked)"]
    FindLocal --> Merged["Standard detection\ngit branch --merged\n(effort 1+)"]
    FindLocal --> Cherry["Rebase-aware detection\ngit cherry\n(effort 2+)"]
    FindLocal --> TreeSHA["Tree SHA comparison\n(effort 2+)"]
    FindLocal --> EmptyDiff["Empty-diff detection\ngit diff --quiet\n(effort 2+)"]
    FindLocal --> PatchID["Patch-ID matching\ngit patch-id\n(effort 3)"]
    FindLocal --> SimMerge["Simulated merge\ngit merge-tree --write-tree\n(effort 3)"]
    FindLocal --> Squash["Squash-merge detection\ncombined patch-id\n(effort 3)"]
    FindLocal --> GoneUpstream["Deleted-upstream detection\nrequires a fetch (or --dry-run)"]
    FindLocal --> Orphans[Find orphan worktrees]
    ForgeAsk --> SelectLocal
    Merged --> SelectLocal[Unified multiselect:\nbranches + worktrees]
    Cherry --> SelectLocal
    TreeSHA --> SelectLocal
    EmptyDiff --> SelectLocal
    PatchID --> SelectLocal
    SimMerge --> SelectLocal
    Squash --> SelectLocal
    GoneUpstream --> SelectLocal
    Orphans --> SelectLocal
    SelectLocal --> RemoveWT[Remove selected worktrees]
    RemoveWT --> UseWT{Worktrunk\nenabled?}
    UseWT -- Yes --> WTRemove[wt remove]
    UseWT -- No --> GitWTRemove[git worktree remove]
    WTRemove --> DeleteLocal[Delete local branches\ngit branch -D]
    GitWTRemove --> DeleteLocal
    DeleteLocal --> RemoteCheck
    LocalCheck -- Yes --> RemoteCheck

    RemoteCheck{Remote deletion disabled?}
    RemoteCheck -- No --> FindRemote["For each remote:\nfind merged remote branches\n(same strategies, vs remote/target)"]
    FindRemote --> SelectRemote[User selects branches]
    SelectRemote --> DeleteRemote[Delete remote branches\ngit push --delete --force-with-lease]
    DeleteRemote --> Done
    RemoteCheck -- Yes --> Done

    Done([Done])
```

## Development

This project uses [mise](https://mise.jdx.dev/) for task management. You need
[rustup](https://rustup.rs/) and mise installed beforehand: mise deliberately
does not manage Rust, which comes from rustup (see `rust-toolchain.toml`).
Start by installing the tools and the git hooks:

```sh
mise install            # Install the pinned tools (git-cliff, prek, nextest, …)
prek install            # Install the pre-commit and commit-msg git hooks
```

The hooks check formatting and the commit convention locally. Run Clippy
separately with `mise run lint`; it also runs in CI.

```sh
mise run build          # Build the project
mise run test           # Run tests with cargo-nextest
mise run lint           # Run clippy
mise run lint:actions   # Lint the GitHub Actions workflows
mise run format         # Format code
mise run format:check   # Check formatting without rewriting files
mise run check          # Run all non-modifying checks
mise run cover          # Generate lcov coverage report
mise run changelog      # Preview the next version and changelog
mise run ship:validate  # Validate the gh-ship release setup (needs gh + the gh-ship extension)
mise run man            # Collect the generated man pages and completions
mise run setup          # Install the binary, man pages and zsh completions locally
```

See [Contributing: Tasks](CONTRIBUTING.md#tasks) for the maintained task inventory
and [validation guidance](CONTRIBUTING.md#before-you-push) for choosing checks.

### Commits

[Conventional Commits](https://www.conventionalcommits.org/), enforced by
Commitizen with [Emotional](https://github.com/noirbizarre/emotional) via the
prek `commit-msg` hook (a local check: the CI lint job runs the other hooks,
not this one).
The changelog and the next version number are derived from them, so the type
and scope matter.

### Releases

Orchestrated by [gh-ship](https://github.com/noirbizarre/gh-ship), with the
version and the changelog produced by [git-cliff](https://git-cliff.org)
(`cliff.toml`). gh-ship never versions and never writes changelogs; it drives
the lifecycle:

1. push to `main` → `gh ship prepare` opens or updates the **Release PR** on
   the `release/next` branch, carrying the `Cargo.toml` bump and the changelog;
2. review the changelog and merge that PR;
3. `gh ship release` tags the merge commit as `X.Y.Z`, drafts the release,
   attaches the cross-compiled binaries, publishes the crate to crates.io, and
   only then makes the release public.

Maintainers do not tag by hand. `gh ship validate` runs in CI, so a workflow
that stops satisfying the contract fails on a pull request rather than
mid-release.

## License

MIT
