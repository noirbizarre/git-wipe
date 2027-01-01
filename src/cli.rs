//! Argument types only.
//!
//! No behaviour lives here: parsing is one concern and doing the work is
//! another, and keeping them apart is what lets the library be used without
//! the CLI.

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Parser, Subcommand};
use console_colors::ColorArgs;

/// The colours of `--help`. Clap's defaults are only bold and underlined.
///
/// ANSI palette colours rather than RGB, so they follow the terminal's theme.
/// Errors keep clap's own colours.
const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Magenta.on_default());

/// Wipe out merged local branches and worktrees
#[derive(Debug, Parser)]
#[command(
    name = "git-wipe",
    version,
    about,
    long_about = None,
    styles = STYLES,
    // `wrap_help` follows the terminal's width; very long lines are hard to read.
    max_term_width = 100,
)]
pub struct Cli {
    /// Increase verbosity. Repeat for more.
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// The `--color` and `--no-color` options.
    #[command(flatten)]
    pub color: ColorArgs,

    /// The subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Do the thing.
    Run,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    // Catches the derive mistakes that would otherwise only surface as a panic
    // the first time a user runs the binary.
    #[test]
    fn the_command_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
