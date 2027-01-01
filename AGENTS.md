# AGENTS.md

Notes for anyone — human or otherwise — changing this repository.

## What this project is

Wipe out merged local branches and worktrees

git-wipe is a command-line tool that deletes local branches and worktrees whose
work is already merged. Deleting a branch or worktree is hard to undo, so the
tool analyzes first, asks for confirmation, and refuses to delete anything whose
state changed after the analysis.

## Non-negotiable invariants

Each of these should be enforced by a hook or a test. An invariant nothing
checks is a comment, and it will be violated.

1. **A local or remote branch is deleted only while its tip is still the analyzed tip.** A tip
   that moves after the analysis, a checkout created after selection, or a
   replaced ref survives — enforced by `tests/analyzed_tip.rs`.

## Layout

```text
src/
├── main.rs         the git-wipe binary: command dispatch and error rendering
├── cli.rs          flags, subcommands, help text, and the resolution of their arguments
├── config.rs       the [wipe] git config section and the first-run setup wizard
├── cleaner.rs      the cleanup workflow: fetch, fast-forward, delete what is merged
├── branches.rs     branch classification and merge detection
├── worktrees.rs    discovery of linked worktrees, including orphans
├── status.rs       read-only inventory behind `git wipe status`
├── git.rs          the typed wrapper every git invocation goes through
├── fatal.rs        reports for the errors that stop a run
├── forge/          forge-backed merge detection (GitHub, GitLab, Gitea, Forgejo)
├── user_command.rs configured deletion commands and hooks
├── process.rs      cwd protection for worktrees
├── pid.rs          liveness of the pid in a worktree lock reason
├── message.rs      error and warning text with highlighted values
├── ui.rs           terminal output and prompts
├── report.rs       machine-readable `--json` output
├── duration.rs     values accepted by `--min-age`
├── size.rs         values accepted by `--min-size`
├── units.rs        the `<number><unit>` grammar shared by duration and size
├── parallel.rs     a parallel map over a work queue
├── test_helpers.rs temporary git repositories for tests
├── lib.rs          the library: template scaffolding only
└── error.rs        the library's error type
```

The cleanup engine lives in the binary's modules. The library exposes none of it,
and the integration tests in `tests/` exercise the binary.

## Style

**Every non-obvious line carries a comment saying why.** Not what — the code
says what. Ideally naming the failure it prevents. A comment that restates the
code is worse than none.

**Errors are actionable.** Modules return `anyhow::Result`. A message must
carry the two things the user does not already know: what specifically failed,
and what to do about it. Build user-facing text with `Message` so that values
such as branch names and paths are highlighted in the terminal, and give it the
advice with `Message::help` so that fatal reports show it on its own line. Where a caller
has to react to the kind of failure (`GitCommandError`, `ForgeError`), define a
typed error, with `thiserror` unless its message needs its own rendering code.
`fatal.rs` renders the error chain with `miette-console`.
`console-colors` decides when to color.

**Test names are sentences.** `an_unchanged_input_produces_no_output`, not
`test_run_2`. The name should say what would be broken if it failed.

## Commits

Conventional Commits, enforced by Commitizen with Emotional on `commit-msg`. The type becomes a
changelog heading, so choose it as if someone will read it in release notes —
because they will.

## Releases

Driven by gh-ship. Never bump a version or push a tag by hand: `cliff.toml`
derives the version from the commit history, `prepare-release` applies it, and
`.github/ship.yml` is the contract between them. See CONTRIBUTING.md.

## Before you push

Follow [CONTRIBUTING.md's validation guidance](CONTRIBUTING.md#before-you-push)
to choose checks relevant to the change and report any skipped checks in your
handoff or PR description.

## This repository is generated from a template

The toolchain, hooks, CI and release workflows come from
[rust.tpl](https://github.com/noirbizarre/rust.tpl). `mise tpl:update` fetches the
latest render and `mise tpl:merge` applies it. Files carrying template-owned content end with
project-specific section markers: add below them. Global mise tools instead go
between the begin/end project-specific tools markers inside `[tools]`.

Changing template-owned content here fixes it in one repository. Changing it in
the template fixes it in all of them — prefer that.
