<p align="center">
  <img src="https://raw.githubusercontent.com/noirbizarre/git-wipe/main/docs/images/logo.svg" alt="git-wipe">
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

![Interactive cleanup of merged local and remote branches and a linked worktree, preserving unfinished work](docs/images/demo.gif)

## Features

- **Clean up branches and worktrees** locally and on configured remotes, including orphaned worktrees.
- **Inspect before acting** with interactive selection, `--dry-run`, or the read-only `git wipe status`.
- **Protect ongoing work** with protected and ignored branch patterns, worktree guards, and leased remote deletions.
- **Find rewritten merges** with tunable detection and optional [forge lookup](#forge-detection) for
  GitHub, GitLab, Gitea and Forgejo.
- **Fit your workflow** with first-run setup, git config, JSON output, and optional
  [custom deletion commands](#custom-deletion-commands) for worktrees and branches, such as a
  [worktrunk](#recipe-worktrunk) recipe.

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
cargo install --locked git-wipe
```

Or grab a prebuilt binary for your platform from the
[latest release](https://github.com/noirbizarre/git-wipe/releases/latest).

From a checkout:

```sh
cargo install --path .
```

Installing `git-wipe` makes the `git wipe` command available.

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
`share/man/man1/` and, for bash, zsh and fish, `share/bash-completion/completions/`,
`share/zsh/site-functions/` and `share/fish/vendor_completions.d/`, laid out as a prefix. Install by hand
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

The build generates completions for bash, zsh, fish, elvish and PowerShell
(`mise run man` collects them in `dist/completions/`); the release archives and
the Homebrew and AUR packages include bash, zsh and fish. Drop the relevant file
into your shell's completion directory.

## Usage

Run `git wipe` with no arguments: it works interactively, showing what it found
and prompting before every destructive step.

In selection lists:

- **Arrow keys** move; **Space** toggles an item; **Enter** accepts the checked items, including an empty selection.
- **Type** to filter branch names or orphan-worktree paths. Hidden items stay selected.
- **PageUp/PageDown** jump through searchable lists; **Ctrl+A** or **Home** inverts the entire selection.
- **Esc** clears the search, or cancels if it is empty. **Ctrl+C** cancels immediately.

Short remote lists do not enable search. Confirmation prompts accept `y` or `n`; Enter accepts the displayed default.
Setup fields are pre-filled and editable. Esc or Ctrl+C cancels setup without saving.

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

Other flags tune scope (`--local-only`, `--no-worktrees`, …), detection (`--effort`, `--jobs`),
and worktree safety (`--min-age`). Run `git wipe -h` for a summary or `man git-wipe` for the full reference.
See [Man pages and completions](#man-pages-and-completions) for installation.

Busy-worktree protection is **enabled by default**. A live process whose current working directory
is in a worktree (including a subdirectory) keeps that worktree and its branch from being removed,
even with `--yes` or `--json`. The skip message identifies its PID and command name.
Explicit `--force` bypasses Busy, but other guards such as locks and age/size limits still apply.

Use `--check-busy` / `--no-check-busy` to override `wipe.checkBusy` (last flag wins).
Disabling it skips process scanning for both cleanup and `status`.

Detection is best-effort on Linux and macOS/BSD; it is unavailable on Windows.
Interactive shells and git-wipe's own process ancestry are excluded. Open files alone do not count,
and processes starting after the scan may be missed. If detection is unavailable, cleanup proceeds without this guard.

### Status

`git wipe status` (alias `git wipe list`) lists branches and worktrees without fetching, prompting, or changing anything.

It also works before setup: unconfigured repositories default to protecting `main` and `master`.

```console
$ git wipe status
BRANCH               PATH                 SIZE  AGE  STATUS
  blog-archive       ~/src/blog-archive   -     34w  merged,clean
  submit-to-registry ~/src/islamabad      -     30w  merged,dirty
  (detached)         ~/src/tree-sitter-x  -     29w  orphan,clean
  fix/typo           -                    -     3h   merged,gone
* migrate-vfs        ~/src/slicc          -     2h   unmerged
```

Sizing walks each worktree's directory tree, so by default `SIZE` is always
`-`: pass `--size` to compute and show it (or `--min-size`, which implies it):

```console
$ git wipe status --size
BRANCH               PATH                 SIZE    AGE  STATUS
  blog-archive       ~/src/blog-archive   160.7M  34w  merged,clean
  submit-to-registry ~/src/islamabad      116.1M  30w  merged,dirty
  (detached)         ~/src/tree-sitter-x  6.0M    29w  orphan,clean
  fix/typo           -                    -       3h   merged,gone
* migrate-vfs        ~/src/slicc          2.8G    2h   unmerged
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
  removal: here it is a *display filter*, and the configured `wipe.minAge` is
  deliberately not inherited so a safety setting cannot silently truncate the
  inventory. Entries whose age could not be established are always kept.
- `--min-size <SIZE>` keeps only entries at least that large, with the same
  guard-vs-filter distinction as `--min-age`: `wipe.minSize` is not inherited,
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

`--json` prints a single document to stdout describing what was detected and done.
Human-readable logs are suppressed, except that `--verbose` still prints command logs to stderr.
Output is formatted and colored on supported terminals, compact and uncolored when piped.
Use `NO_COLOR` or `--no-color` to disable colors.

```sh
git wipe --json | jq '.summary'
git wipe --json --dry-run | jq '.local.branches[] | select(.reason == "gone")'
git wipe config list --json | jq '.protected'
```

**`--json` implies `--yes` and can delete branches and worktrees.** Add `--dry-run` to preview cleanup,
or use `git wipe status --json` for a read-only inventory.

- Deleted-upstream branches still require `--delete-gone` for unattended cleanup.
- Dirty worktrees still require `--force`.
- Unconfigured repositories return an error instead of starting setup. Run `git wipe` interactively first.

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
| `errors` | Failed operations, each with `action`, `target`, `kind` (`network`, `auth`, `other`) and `message`; `details`, when present, is a list of lines giving the underlying causes, such as the output of a failed hook, or for a failed pull the blocking files, how to recover and the worktree |
| `summary` | `local_branches_deleted`, `remote_branches_deleted`, `worktrees_removed`, `errors`, `freed_kb` (bytes freed by removed worktrees, in kibibytes; zero unless `--size`, `--min-size` or `wipe.minSize` requested sizing) |

Each local and remote branch entry carries a `reason`: `merged`, `gone`,
`pr-merged` or `pr-closed` (see [Forge detection](#forge-detection)). The historical
`merged` candidate arrays include Git-detected merges and both kinds of
forge-confirmed candidates; `pr_merged` and `pr_closed` distinguish the latter.
For example, a closed request can appear as
`{"branch":"feature/abandoned","reason":"pr-closed","selected":true,"status":"dry_run"}`
in `local.branches`, with `"feature/abandoned"` in `local.pr_closed`.

Item statuses are `updated`, `deleted`, `removed`, `skipped`, `locked`, `busy`,
`too_young`, `too_small`, `failed` or `dry_run`. After arguments are successfully
parsed, a fatal error still yields a document (with `status: "error"`) and a
non-zero exit code. Argument-parsing errors use the CLI's text diagnostics instead.

The nested entries carry these fields:

| Entries | Fields |
| --- | --- |
| `fetch.remotes` | `name`, `status` |
| `pull.branches` | `branch`, `remote`, `upstream`, `status` |
| `local.branches` | `branch`, `reason`, `selected`, `status`, and `worktree` (its path) when it has one |
| `local.worktrees` | `path`, `branch` when known, `kind` (`branch`, or `orphan` when its branch no longer exists), `status`, and `size_kb` (kibibytes) when sizing was requested |
| `remotes[].branches` | `branch`, `reason`, `status` |

Each entry in `local.worktrees` also carries an optional `stale_lock` field
(`pid`, `reason`, `action`: `unlocked` or `would_unlock`), present whenever
that worktree's lock was found stale and cleared -- regardless of its
eventual `status`, which reflects whatever happened next (`removed`,
`dry_run` or `failed`). An unselected or skipped worktree keeps its lock.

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
git wipe config set deleteWorktree './scripts/remove-worktree'

# Disable process-table scanning (set true to enable it again)
git wipe config set checkBusy false

# Add a protected branch pattern
git wipe config add protected 'release/*'
git wipe config remove protected 'release/*'

# Ignore a single branch
git wipe config set branch.experiment.wipe-ignored true
git wipe config unset branch.experiment.wipe-ignored

# Manage user-wide preferences, including outside a repository
git wipe config set --global effort 3
git wipe config get --global effort

# Read the effective value, or all entries of a list
git wipe config get effort
git wipe config get --all protected
```

The commands are `set`, `get`, `add`, `remove`, `unset`, and `list`.
Short keys expand to `wipe.<key>`; full `wipe.*` keys and
`branch.<name>.wipe-protected` / `branch.<name>.wipe-ignored` are accepted too.
Values are validated, and unrelated or unknown keys are refused.
`set` replaces every entry of a key in the selected scope; `add` appends and
`remove` deletes exact matching values, preserving other entries and their order.
Literal removal requires Git 2.30 or later.
`unset` removes the entire key from that scope. Removing absent values is a no-op;
trying to remove an inherited value locally explains how to locate its source.
`get` prints the last stored value to stdout, or every value with `--all`, and exits 1 if absent.
`list` retains its human-readable summary of effective settings and defaults on stderr.
See `git wipe config set --help` for examples, or `man git-wipe-config-set`.

With `--json`, successful configuration edits emit one acknowledgement with
`status: "success"`, `action` (the subcommand), `scope` (`local` or `global`),
`target` (the full key), and `value` (the supplied value, or `null` for `unset`).
`get --json` returns `status`, `action`, `target`, `scope` (`effective` or `global`), and
`values` (an array containing the last value, or all values with `--all`). An absent
key returns `status: "missing"`, an empty array, and exit status 1.
`config list --json` returns every setting in snake case, such as `min_age` for `wipe.minAge`. A setting that is not
configured is `null`, except `protected` and `ignore`, which are empty lists. Two names are plural: `remotes` and
`forge_repos`. The document adds `configured` (whether a `[wipe]` section exists), `branch_protected` and
`branch_ignored` (the branches that carry their own flag). Interactive setup requires
a terminal and cannot run with `--json`.

Fatal status errors retain the status inventory schema with empty `entries`.
Fatal cleanup errors preserve requested settings; settings that could not be
resolved are `null`. Configuration errors contain `version`, `status: "error"`,
`action`, `scope`, `target`, and `errors` instead of a cleanup report.

## Configuration

Configuration is read from the `[wipe]` section of your git config at any
scope (local, global or system). By default, edits write to the repository-local
`.git/config`, shared by linked worktrees. Every config action accepts `--global`:
edits then target Git's user-wide configuration file and reads use only global settings.
This works outside repositories, and the flag can precede or follow the action.
Git selects the files using its standard HOME/XDG rules and environment overrides;
scoped include handling also follows `git config`.
Scalar values use Git's last-value precedence. Lists accumulate across scopes, so
replacing or unsetting a local list does not erase inherited global entries.
Key names are not case-sensitive: this document writes them in camel case for readability,
and Git stores them as `wipe.deleteworktree`, `wipe.noremote` and so on.
The stored configuration looks like:

```ini
[wipe]
    protected = main
    protected = master
    protected = release/*
    ignore = wip/*
    remote = origin
    deleteWorktree = ./scripts/remove-worktree
    effort = 3
    minAge = 2h
    minSize = 100M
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
| `deleteWorktree` | shell command | Command that removes a worktree instead of `git worktree remove`. Defaults to Git's own removal (see [Custom deletion commands](#custom-deletion-commands)) |
| `deleteBranch` | shell command | Command that deletes a local branch instead of git-wipe's own checked deletion. Defaults to the built-in deletion |
| `beforeDeleteWorktree` | shell command | Command that runs before each worktree is removed. A failure skips that worktree (see [Hooks](#hooks-around-a-deletion)) |
| `afterDeleteWorktree` | shell command | Command that runs after each worktree is removed. A failure prints a warning |
| `beforeDeleteBranch` | shell command | Command that runs before each local branch is deleted. A failure skips that branch |
| `afterDeleteBranch` | shell command | Command that runs after each local branch is deleted. A failure prints a warning |
| `worktrunk` | bool | Deprecated; replaced by `deleteWorktree` (see [Migrating from `wipe.worktrunk`](#migrating-from-wipeworktrunk)) |
| `ignoreLocks` | bool | Ignore dependency lock-file changes when classifying dirtiness. Defaults to `true`; `--no-ignore-locks` disables it for cleanup and `status` |
| `checkBusy` | bool | Protect worktrees used by live processes and show `busy` in `status`. Defaults to `true`; `--check-busy` / `--no-check-busy` override it |
| `effort` | `1`-`3` | How thorough merge detection should be. Defaults to `2`; `--effort` overrides it |
| `minAge` | duration | Minimum age a worktree must have before it may be removed, e.g. `30s`, `2h`, `7d`. Defaults to `0s` (no guard); `--min-age` overrides it |
| `minSize` | size | Minimum on-disk size a worktree must have before it may be removed, e.g. `512B`, `100K`, `100M`, `2G`. Defaults to `0B` (no guard); `--min-size` overrides it |
| `jobs` | integer >= 1 | How many read-only git probes analysis may run at once. Defaults to the CPU count; `--jobs` overrides it, `--verbose` forces `1` |
| `forge` | `true`, `false` or a forge name | Ask the forge about merged or closed pull/merge requests before trying git (see [Forge detection](#forge-detection)). `true` (also `on`, `yes`, `1`, `auto`) identifies the forge from each remote URL; `false` (also `off`, `no`, `0`) disables it; `github`, `gitlab`, `gitea`, `forgejo` (or its alias `codeberg`) forces a kind for self-hosted instances whose host name does not give it away. Off when omitted; `--forge` enables it and `--no-forge` disables it |

### Custom deletion commands

By default, git-wipe removes a worktree with `git worktree remove` and deletes a branch itself, after checking
that the branch still points at the commit it analyzed. Two optional settings replace these steps with a shell
command, for example to run a team's own hooks or to use another worktree manager.

- `wipe.deleteWorktree` replaces the removal of each worktree. The command must remove the worktree and leave the
  branch in place. git-wipe then deletes the branch, as usual, after checking that its tip is unchanged.
- `wipe.deleteBranch` replaces the deletion of each local branch. It runs after the same tip check.
  Deletion of remote branches is not affected.

Each setting can be global or repository-local, so one repository can use a different command. A local value
replaces a global one. To return to Git's own removal in one repository while a global command is set, set a local
command that runs Git directly: `git wipe config set deleteWorktree 'git worktree remove ${GIT_WIPE_FORCE:+--force} "$GIT_WIPE_WORKTREE"'`.

The command runs through `sh -c`, from the main worktree (or from the repository directory when it is bare),
never from the worktree being removed. Its standard input is closed, so a command that waits for an answer fails
instead of hanging. Its output is shown only when it fails. The command receives its target in environment
variables, not as a template, so quoting stays under your control:

| Variable | Set when | Value |
|----------|----------|-------|
| `GIT_WIPE_WORKTREE` | `deleteWorktree` | Path of the worktree to remove |
| `GIT_WIPE_BRANCH` | The worktree has a branch, and always for `deleteBranch` | Branch name. Unset for a detached or orphan worktree |
| `GIT_WIPE_TIP` | The branch is known | Commit the branch pointed at when git-wipe judged it safe to delete |
| `GIT_WIPE_FORCE` | git-wipe decided the removal must be forced | `1`. Set for a worktree that holds changes you chose to force-remove, for a worktree whose only changes are [ignored ones](#dependency-lock-files-and-session-markers), and for an orphan worktree |

A command that fails (any exit status other than 0) is reported as a failed removal or deletion, and the worktree
and branch are left as they are. A command that exits with status 0 is also reported as failed when the worktree
still exists or is still registered with Git, or when the branch still exists.

Things to know:

- `deleteBranch` does not get the atomic check that git-wipe's own deletion applies. To keep that protection, pass
  the analyzed commit to Git: `git update-ref -d "refs/heads/$GIT_WIPE_BRANCH" "$GIT_WIPE_TIP"`.
- A `deleteBranch` command also takes over the cleanup of the branch's `branch.<name>` configuration section.
- If a `deleteWorktree` command deletes the branch itself, git-wipe finds it already gone and does not report an error.
  The tip check then no longer protects that branch.
- `--dry-run` shows the command it would run and does not run it. `--no-worktrees` and `--remote-only` never run
  `deleteWorktree`.
- The commands are stored in Git configuration and run as shell commands, with the same trust as Git aliases and hooks.
  Only use them from configuration you control.

<a id="hooks-around-a-deletion"></a>

#### Hooks around a deletion

To add one step without replacing the deletion, set a hook. Four optional settings hold a shell command each:
`wipe.beforeDeleteWorktree`, `wipe.afterDeleteWorktree`, `wipe.beforeDeleteBranch` and `wipe.afterDeleteBranch`.
They run around git-wipe's own deletion and around a `deleteWorktree` or `deleteBranch` command alike.

- A worktree hook receives the same variables as `deleteWorktree`: `GIT_WIPE_WORKTREE`, `GIT_WIPE_BRANCH`,
  `GIT_WIPE_TIP` and `GIT_WIPE_FORCE`. A branch hook receives `GIT_WIPE_BRANCH` and `GIT_WIPE_TIP`.
- A before-hook runs after git-wipe has confirmed that the worktree or branch is unchanged since analysis. If it
  fails, that worktree or branch is not deleted and the failure is reported like any failed deletion.
- An after-hook runs once the deletion has succeeded. If it fails, git-wipe prints a warning, because the deletion
  cannot be undone, and still counts the deletion as done.
- When a `deleteWorktree` command deletes the branch itself, the branch hooks do not run for that branch.
- `--dry-run` prints one line per hook, before and after the line for the deletion, and does not run them.
- Hooks run the way `deleteWorktree` does: through `sh -c`, from the main worktree, with standard input closed, and
  with the same trust as Git aliases and hooks.

```sh
git wipe config set beforeDeleteWorktree './scripts/before-remove "$GIT_WIPE_WORKTREE"'
git wipe config set afterDeleteWorktree './scripts/after-remove "$GIT_WIPE_WORKTREE"'
```

<a id="recipe-worktrunk"></a>

#### Recipe: worktrunk

[Worktrunk](https://worktrunk.dev) removes a worktree and runs its pre-remove and post-remove hooks. Its `wt remove`
command takes a branch name or a path in the same position, so the branch is used when there is one and the path
otherwise. `--no-delete-branch` leaves the branch for git-wipe, `--foreground` and `--yes` keep the command
synchronous and non-interactive, and `GIT_WIPE_FORCE` forwards a forced removal:

```sh
git wipe config set deleteWorktree \
  'wt remove "${GIT_WIPE_BRANCH:-$GIT_WIPE_WORKTREE}" --foreground --yes --no-delete-branch ${GIT_WIPE_FORCE:+--force}'
```

#### Recipe: a script that replaces the removal

A script replaces the removal when it needs full control, for example to run the steps in one shell. To add a step
around git-wipe's own removal, use the [hooks](#hooks-around-a-deletion) instead. The script must not delete the
branch, and it must accept a worktree without a branch:

```sh
#!/bin/sh
set -eu
./scripts/before-remove "$GIT_WIPE_WORKTREE"
git worktree remove ${GIT_WIPE_FORCE:+--force} "$GIT_WIPE_WORKTREE"
./scripts/after-remove "$GIT_WIPE_WORKTREE"
```

```sh
git wipe config set deleteWorktree ./scripts/remove-worktree
```

A task runner works the same way, as long as the task accepts the worktree path (`GIT_WIPE_WORKTREE`) for worktrees
without a branch, forces the removal when `GIT_WIPE_FORCE` is set, and keeps the branch.

#### Migrating from `wipe.worktrunk`

`wipe.worktrunk` is deprecated. git-wipe no longer detects a `[worktrunk]` section, no longer asks whether to use
worktrunk, and no longer accepts `--worktrunk` or `--no-worktrunk`.

- `wipe.worktrunk = true` still works for now. git-wipe runs the worktrunk recipe above as the removal command and prints
  a warning that names it.
- `wipe.worktrunk = false` has no effect and prints a warning. Unset it with `git wipe config unset worktrunk`.
- `wipe.deleteWorktree`, when set, takes precedence; `wipe.worktrunk` is then ignored with a warning.
- `git wipe setup` offers to replace `wipe.worktrunk = true` with the equivalent `wipe.deleteWorktree` command,
  and drops `wipe.worktrunk = false`. A value inherited from global configuration is not removed: unset it with
  `git wipe config unset --global worktrunk`.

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
git wipe config set ignoreLocks false
# Equivalent: git config wipe.ignoreLocks false

# Restore the default
git wipe config unset ignoreLocks
```

Precedence is CLI, then `wipe.ignoreLocks` in Git configuration, then the enabled default.
The setting is a boolean; it does not customize the built-in filename list.

### Remote deletion preferences

Remote selection authorizes deleting branches **on the remote repositories**, not just local remote-tracking refs.
Selecting no remotes during setup stores `wipe.noRemote=true`, so remote deletion is never proposed.
First-run setup without any available remotes also disables remote deletion, including for remotes added later.
Re-running setup without remotes keeps the existing setting, and says so when it still allows remote deletion.

```sh
# Disable remote deletion globally
git wipe config set --global noRemote true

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

Choosing remotes in setup explicitly enables remote deletion locally, overriding a global disable.
`config add remote` and `config set remote` only edit the destination list; use
`git wipe config set noRemote false` to enable deletion explicitly.
Removing entries from the remote list does not disable deletion; use `noRemote true`.
Existing configurations without `noRemote` keep their previous deletion behavior.

First-run setup is skipped only when a `[wipe]` section exists at any scope and a branch is protected, through
`wipe.protected` or `branch.<name>.wipe-protected`. Other inherited settings, such as a global `noRemote`, do not
skip it: the wizard starts and keeps them. Multi-value remote settings accumulate across Git config scopes;
`--remote` replaces the whole deletion list for a single invocation.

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
git wipe config add forgeRepo https://gitlab.com/group/project.git
git wipe config remove forgeRepo https://gitlab.com/group/project.git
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

On GitHub, a **merged** pull request also counts if your branch is still at a commit
that a force push replaced in that pull request (the last 20 force pushes are
checked). This covers stacked pull requests: when the lower one merges, GitHub
rebases the branch above it, and your local copy stays at the previous commit. That
commit was already pushed, so a branch holding unpushed commits is still kept.
A commit dropped from the pull request by the force push does not prevent the
branch from being reported as `pr-merged`.

Among retrieved requests, when both a merged and a closed request match the
current tip, `pr-merged` wins. Any retrieved matching finished request qualifies;
another open request does not veto it.

**Forge API failures never make a run fail.** Whatever it cannot answer is left to the
offline strategies, which behave exactly as without `--forge`:

- *Resolved*: a merged or closed request matches the tip; the branch is
  `pr-merged` or `pr-closed` respectively.
- *Not found*: no merged or closed request, or none matching the tip; git decides.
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

On first run (when there is no `[wipe]` config section, or no protected branch), an interactive
setup wizard runs automatically. If no `wipe.remote` or `wipe.noRemote` is inherited, only `origin` is pre-selected
for remote deletion:

1. Auto-detects local branches and pre-selects well-known ones (`main`, `master`, `develop`, `development`)
2. Asks for additional protected patterns (e.g. `release/*`)
3. Asks for branch patterns to ignore entirely (e.g. `wip/*`)
4. Lists available remotes and asks which remote repositories to delete branches from; selecting none disables
   remote deletion while keeping fetching and local cleanup
5. If the deprecated `wipe.worktrunk = true` is set, offers to replace it with a `wipe.deleteWorktree` command
   (see [Migrating from `wipe.worktrunk`](#migrating-from-wipeworktrunk)); otherwise asks nothing about worktree removal
6. If a remote points at a known forge (GitHub, GitLab, Gitea or Forgejo, recognised from its URL alone, with no
   network access), asks whether to enable [forge detection](#forge-detection). With remotes on different forges,
   the question lists each detected forge provider once, without remote names. Declining, or having no recognisable
   forge, keeps the offline
   behaviour; `git wipe setup` reruns the wizard at any time

When re-run on an already configured repository, every step is pre-filled from
the current settings (protected branches and patterns, ignored patterns,
remotes and forge), so pressing Enter at each step saves the same
configuration. Settings the wizard does not ask about (`effort`, `minAge`,
`minSize`, `jobs`, `ignoreLocks`, `checkBusy`, `forgeRepo`, `deleteWorktree`, `deleteBranch` and the
four hook settings) are kept as they are.

## How it works

Cleanup runs in four steps:

1. **Fetch and prune.** Refresh configured remotes and remove stale remote-tracking refs.
   Uses all remotes when `wipe.remote` is unset. Skip this phase with `--no-fetch`;
   phase 2 still fetches eligible upstreams.

2. **Update merge targets.** Fast-forward protected branches to their upstreams, including those in other worktrees.
   Each update fetches only its resolved upstream branch. Ignored upstreams (including upstreams of
   locally ignore-flagged branches) and branches without upstreams are skipped;
   divergence is reported as an error, never resolved with a reset. Skip this phase with `--no-pull`.
   Use both `--no-fetch --no-pull` to skip both update phases.

3. **Clean local branches and worktrees.** Find cleanup candidates and let you choose what to remove.
   Worktrees are removed before their branches. Skip local cleanup with `--remote-only`,
   or worktree removal with `--no-worktrees`, which also keeps the branches checked out in those worktrees.

4. **Clean remote branches.** Offer remote candidates for deletion using `--force-with-lease`,
   so that a branch updated since the analysis is kept.
   Skip with `--local-only` or your [remote deletion preference](#remote-deletion-preferences).
   Use `--remote <NAME>` to choose deletion destinations for one run.

`git wipe status` only runs detection against existing refs: no fetch, updates, prompts, or deletions.

### Merge detection

Protected branches are merge targets; ignored branches are excluded. Local and remote cleanup use the same effort levels,
set with `--effort` or `wipe.effort`. Each level includes the previous ones:

| Effort | Checks |
| --- | --- |
| `1` — fastest | Ancestry: fast-forward and regular merges |
| `2` — default | Also checks rebased commits, identical trees, and branches with no net change since their fork point |
| `3` — most thorough | Adds patch matching, simulated merges, and squash-merge detection; noticeably slower |

Simulated merges require Git 2.38 or later; on older versions the other checks still run.
`--jobs` controls parallel analysis, without changing results.

With opt-in [forge detection](#forge-detection), the forge is asked first over the network.
Merged **and closed-unmerged** requests can qualify for cleanup; offline checks handle anything it cannot answer.

Remote content checks use remote-tracking targets such as `origin/main`, so an unpublished merge into local `main`
does not justify deleting a branch on the remote.

### Selection and safeguards

- **Deleted upstreams:** reported separately from merges, at every effort level. A deleted upstream does not prove
  a merge: unattended cleanup requires `--delete-gone`. Detection needs a successful fetch/prune;
  `--dry-run` and `status` can report stale results with a warning.
- **Default selections:** without forge answers, merged and deleted-upstream branches start checked, except dirty
  worktrees. Orphan worktrees start unchecked. When the forge answers, only `pr-merged` and `pr-closed` branches
  start checked; Git-only findings are unchecked. If the forge is unavailable, the no-forge defaults apply.
- **Dirty worktrees:** require a separate forced-removal selection, unchecked by default.
  `--force` preselects them interactively; `--yes --force` removes them without prompting.
  `--yes` alone (including via `--json`) skips them and preserves their branches.
  [Ignored lock-file and session-marker changes](#dependency-lock-files-and-session-markers) do not count as dirty.
  A worktree whose status cannot be read does.
- **Main worktree:** never removed, whatever the options, because it holds the repository. The branch checked out in it
  is kept too, even when git-wipe runs from a linked worktree.
- **Busy or locked worktrees:** skipped along with their branches. `--force` bypasses Busy protection, not locks.
  A lock containing a PID (e.g. `pid=1234`) is cleared only if that process is confirmed dead;
  `--dry-run` reports the intended unlock without changing anything.
- **Age and size guards:** `--min-age` and `--min-size` protect worktrees below those thresholds, even with `--force`.
  Age uses the latest tracked/untracked file change or HEAD commit date, excluding gitignored build output.
  Both guards are disabled by default.
- **Removal:** selected branches are deleted after worktree removal and safeguards, even if their commits are absent
  from protected targets (possible for closed requests or deleted upstreams).
  Worktrees are removed with `git worktree remove` unless a [custom deletion command](#custom-deletion-commands) is set.

## Jujutsu

git-wipe works in [Jujutsu](https://jj-vcs.dev) (jj) repositories that are **colocated**, which is the
default for `jj git init`. A repository created with `jj git init --no-colocate` has no `.git` directory,
and git-wipe stops with an error. In a colocated repository, bookmarks are Git branches, so merge detection,
fetching and local and remote deletion work as in Git. jj imports a branch deleted by git-wipe, and
`jj op undo` reverts the deletion.

Some features do not apply to jj:

- **No gone-branch detection.** jj stores remote-bookmark tracking in `.jj`, not in Git config, so
  `--delete-gone` and the `gone` reason in `git wipe status` find nothing. Merged remote branches are
  still detected, because jj writes the remote-tracking refs.
- **No current-branch protection.** HEAD is always detached in a colocated repository, because jj has no
  checked-out branch. git-wipe protects no branch by position. Use protected or ignored branch patterns to
  keep a bookmark.
- **No workspace cleanup.** A jj workspace is not a Git worktree, so worktree discovery, `--min-age` and
  the deletion commands have nothing to act on.

## Development

This project uses [mise](https://mise.jdx.dev/) for task management. You need
[rustup](https://rustup.rs/) and mise installed beforehand: mise deliberately
does not manage Rust, which comes from rustup (see `rust-toolchain.toml`).
Start by installing the tools; this also installs the git hooks:

```sh
mise install            # Install the pinned tools and, through a postinstall hook, the git hooks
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
mise run cover          # Run the tests with coverage
mise run changelog      # Preview the changelog for unreleased commits
mise run release        # Preview the next release version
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

1. push to `main` → `gh ship run` opens or updates the **Release PR** on
   the `release/next` branch, carrying the `Cargo.toml` bump and the changelog;
2. review the changelog and merge that PR;
3. `gh ship run` tags the merge commit as `X.Y.Z` and drafts the release, and the
   Publish Release workflow attaches the cross-compiled binaries and publishes the
   crate to crates.io. gh-ship then makes the release public.

Maintainers do not tag by hand. `gh ship validate` runs in CI, so a workflow
that stops satisfying the contract fails on a pull request rather than
mid-release.

## License

MIT
