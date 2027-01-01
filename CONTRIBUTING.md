# Contributing to git-wipe

## Setup

The toolchain is managed by [mise](https://mise.jdx.dev/); every tool is pinned
to an exact build in `mise.lock`, so a local run and a CI run use the same
versions.

```bash
mise install          # the tools and Git hooks
```

Mise's postinstall hook installs both `pre-commit` and `commit-msg` hooks.
Prek installs Commitizen and its Emotional plugin in an isolated Python environment
for commit-message validation.

Windows CI places build outputs and temporary files on a ReFS Dev Drive.
The shared setup action exports `TMP`, `TEMP` and `TMPDIR` for all subsequent
steps and child processes, with temporary storage outside the cached target directory.

Rust itself is not managed by mise: `rust-toolchain.toml` pins the channel, and
rustup installs it. CI uses `dtolnay/rust-toolchain` because it needs per-job
components and cross-compilation targets.

Dev and test profiles use `debug = "line-tables-only"` to retain line-number
backtraces with smaller outputs and less linker IO. Full debugger variable
information requires rebuilding with `CARGO_PROFILE_DEV_DEBUG=2` and/or
`CARGO_PROFILE_TEST_DEBUG=2`. Changing profiles causes a one-time rebuild;
old artifacts do not shrink in place.

Check/Clippy produces metadata, whereas nextest needs linked test executables.
Some compilation between them is expected. Features, compiler versions, coverage
instrumentation and release profiles also change build inputs. Keep these stable
within an edit loop and select Cargo packages/targets for focused checks; a
nextest runtime filter alone does not necessarily reduce compiled targets.

Before committing or opening a PR, choose checks relevant to your changes;
see [Before you push](#before-you-push) for guidance. Clippy runs through
`mise lint` and in CI, rather than in the commit hooks. `mise ci` is an
optional comprehensive check.

## Tasks

Commit `Cargo.lock`: local build, test, coverage and lint tasks use `--locked`,
as does CI, to enforce the committed dependency versions without updating them.
If the lockfile is missing in a fresh project, run `cargo generate-lockfile`
before running these commands.

Dependency updates are explicit: run `cargo update` (or `cargo update -p <package>`
for a targeted update), review the `Cargo.lock` diff, run the relevant checks and
commit the updated lockfile. After intentionally changing dependencies in
`Cargo.toml`, update the lockfile explicitly before running locked tasks.

`mise build` uses source/output freshness checks to avoid starting Cargo when
nothing changed. Cargo handles incremental compilation whenever the task runs.
The default tracks `src/`, `build.rs`, the manifests, toolchain and Cargo config,
and checks the debug binary and library outputs.
Extend `tasks.build.sources` for external path dependencies or build assets.
Adjust its outputs for custom target directories or compilation targets.
After changing environment-only inputs such as `RUSTFLAGS` or `RUSTUP_TOOLCHAIN`,
use `mise run --force build`. Use `mise exec -- cargo build --locked` directly for one-off
profile/target options.

| Command | What it does |
|---|---|
| `mise default` | Format, lint, build and test |
| `mise setup` | Install the binary, man pages and zsh completions locally |
| `mise build` | Build the project |
| `mise cli` | Run `git-wipe` from source (passes flags through) |
| `mise man` | Collect the generated man page and shell completions into `dist/` |
| `mise test` | Run the tests (accepts nextest selectors) |
| `mise test:doc` | Run the documentation tests |
| `mise cover` | Run the tests with coverage |
| `mise format` | Format |
| `mise format:check` | Check formatting without rewriting |
| `mise lint` | Clippy, warnings denied |
| `mise lint:actions` | actionlint over the workflows |
| `mise lint:md` | Check all project Markdown except the generated root CHANGELOG.md |
| `mise spell` | typos |
| `mise check` | Everything that does not modify the working tree |
| `mise ci` | `check` |
| `mise changelog` | Preview the changelog for unreleased commits |
| `mise release` | Show the version the next release would take |
| `mise ship:validate` | Check the release setup with the `gh ship` extension |
| `mise demo` | Record the README demo in a disposable local repository |
| `mise logo` | Flatten the wordmark source into `docs/images/logo.svg` |
| `mise social` | Render the GitHub social preview image |
| `mise tpl:update` | Bring the rendered template ref up to date |
| `mise tpl:diff` | Show what merging the template would change |
| `mise tpl:merge` | Merge the updated rendered template |
| `mise tpl:check` | Update the template ref and report whether merging would change files |

`mise <task>` is a shorthand for `mise run <task>`, but a builtin subcommand of
the same name wins it silently — which is why the format task is `format` and
not `fmt` (`mise fmt` formats `mise.toml`), and why running the binary is
`mise cli` and not `mise run` (`mise run` runs a task). Prefer the explicit
`mise run <task>` in scripts: mise can claim a new name in any release.

## Before you push

Choose checks based on the files changed and the risk. Run relevant tasks
individually rather than launching every check in parallel by default.

- **Rust code:** run `mise lint` (Clippy) and the relevant tests through
  `mise test`, which accepts nextest selectors. Target affected packages
  and tests instead of running the whole suite by default. For example,
  replacing the placeholders with the affected package and test name:

  ```sh
  mise test -p <package> -E 'test(<test_name>)'
  ```

  After changing a library's public API or documentation examples, also run
  `mise test:doc`.

- **Documentation, workflows or tooling:** run the relevant checks, such as
  `mise lint:md`, `mise spell` or `mise lint:actions`.
  Documentation-only changes do not require Rust lint or tests.

Broaden validation when the change warrants it. `mise ci` is available as
an optional comprehensive check, not a prerequisite for committing, pushing or
opening a PR.

If a local check is unavailable or prohibitively expensive, proceed with the
commit or PR and report which checks ran, which were skipped and why in the
handoff or PR description. CI provides full validation.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/), enforced by
Commitizen with [Emotional](https://github.com/noirbizarre/emotional) on `commit-msg`.
The hook checks Emotional's Conventional Commit grammar; subject case and length
remain authoring conventions. The type selects the changelog section, and a `!`
or a `BREAKING CHANGE:` footer drives the version bump — so the message is part
of the release, not paperwork around it.

The pre-commit hooks format and check project Markdown with rumdl and validate
EditorConfig settings. The generated root `CHANGELOG.md` is excluded because
git-cliff owns it. Run `mise lint:md` for a non-rewriting Markdown check.
Rumdl owns Markdown list indentation and the 120-column prose limit, with tables
and code blocks exempt from line wrapping.
Markdown and Rust keep their EditorConfig editor defaults but are excluded from the generic EditorConfig hook;
rumdl and `cargo fmt` own their syntax-aware formatting checks, including prose and embedded strings.
Other file types are checked by the EditorConfig hook.

The official typos hook checks source files on `pre-commit`. Commit-message
spelling checks are temporarily disabled pending
[the upstream commit/rebase fix](https://github.com/crate-ci/typos/pull/1605).
Commitizen still validates commit messages on `commit-msg`.

## Releases

Releases are run by [gh-ship](https://github.com/noirbizarre/gh-ship).
**Never bump a version or push a tag by hand.**

1. A push to `main` triggers 🚢 Ship, which runs `gh ship run` and selects preparation.
2. `prepare` dispatches 🚀 Prepare Release, which asks git-cliff for the next
   version, writes `CHANGELOG.md`, bumps `Cargo.toml`, commits, and uploads a
   `ship.release.json` artifact describing what would ship.
3. gh-ship opens (or updates) the Release PR from `release/next`. Review it.
4. Merging it triggers 🚢 Ship again, where `gh ship run` selects publication: it tags the
   merge commit, creates a draft release, dispatches 📦 Publish Release to
   attach the binaries and publish to crates.io, then makes the
   release public.

Nothing to release is the normal case for step 1, and costs one workflow run
reporting `changed: false`.

`gh ship validate` runs on every pull request, so a broken release contract
fails on the PR rather than mid-release.

### Repository requirements

The release jobs authenticate as a GitHub App, not with `GITHUB_TOKEN` — the
default token cannot trigger workflows, so a Release PR it authored would show
no CI results. That means the repository needs:

- a `release` environment holding the variable `APP_CLIENT_ID` and the secret
  `APP_PRIVATE_KEY`.
- the corresponding GitHub App installed on `noirbizarre/git-wipe` with
  Contents, Actions, Pull requests and Issues read/write permissions.

Preparation runs `gh ship sign` to re-create the release commit with GitHub's signature.

Also configure:

- squash-merge settings of `squash_merge_commit_title: PR_TITLE` and
  `squash_merge_commit_message: BLANK`, so the squash commit subject is the
  Conventional Commit title from `.github/ship.yml`.
- ownership of the crate name `git-wipe` on crates.io, and Trusted Publishing
  configured for owner `noirbizarre`, repository `git-wipe`, workflow
  `publish-release.yaml`, and environment `release`.
- a `homebrew` environment holding the secret `TAP_TOKEN`, scoped to push to
  `noirbizarre/homebrew-tap` only.
- an `aur` environment holding the secret `AUR_SSH_PRIVATE_KEY`, for the AUR
  account that maintains the three packages `git-wipe`, `git-wipe-bin` and `git-wipe-git`.

### Documentation and coverage services

Onboard `noirbizarre/git-wipe` to Codecov for coverage and test results.

## This repository is generated from a template

The toolchain, hooks, CI and release workflows come from
[rust.tpl](https://github.com/noirbizarre/rust.tpl):

```bash
git tpl status     # is there a template update pending?
mise tpl:update    # advance refs/tpl/<id>; may save migrated answers
mise tpl:diff      # read what merging it would change
mise tpl:merge     # take it
```

`tpl:update` advances the rendered ref without merging rendered files or changing
HEAD or the index. It may save migrated answers in `.config/git.tpl.toml` as an
unstaged edit. `tpl:check` runs update first and has the same migration behavior.
Rendered changes reach your branch when you merge.

`mise install` provides git-tpl through the declared `cargo:` tool. With
cargo-binstall available, mise downloads its release archive rather than
compiling the libgit2 dependency from source.

Files carrying template-owned content — `mise.toml`, `prek.toml`, `Cargo.toml` —
have project-specific section markers. Add below them, or put global mise
tools between the begin/end project-specific tools markers. Git's 3-way merge
then preserves your additions across updates. A fix that belongs to every
project belongs in the template, not here.

## Recording the README demo

Run `mise run demo` to build the current checkout and regenerate
`docs/images/demo.gif` from `docs/demo.tape`. The task installs VHS;
Bash, Git and ffmpeg must already be available on your system PATH.

`docs/demo.sh` creates a temporary working repository, a local bare `origin`,
merged branches and a linked worktree. The recording shows interactive local
and remote cleanup while preserving an unfinished branch. No hosted repository
or credentials are needed. Git configuration is isolated from your personal
settings, and the temporary sandbox is removed even if recording fails.

Edit the tape to adjust commands, timing or appearance, and the shell helper to
change the fixture. The helper checks the remaining local and remote branches
and worktree removal after each recording. Review the GIF before committing it;
recording is deliberately excluded from the normal build and check tasks.
