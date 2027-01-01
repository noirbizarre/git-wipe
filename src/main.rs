//! The git-wipe binary.

#![allow(clippy::result_large_err)]

use std::process::ExitCode;

use miette_console::ConsoleHandler;

mod cli;

use cli::{Cli, Command};

fn main() -> ExitCode {
    // Rather than `Cli::parse()`: it also records `--color` or `--no-color`, so
    // that help, argument errors and error reports all follow the same choice.
    let args: Cli = console_colors::parse();

    let verbose = args.verbose > 0 || std::env::var_os("RUST_BACKTRACE").is_some();
    install_diagnostic_handler(verbose);

    let result = match args.command {
        Command::Run => git_wipe::run(),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Rendered here rather than returned as `miette::Result`, so the
            // exit code is chosen explicitly instead of inherited from
            // whatever the report wrapper decides.
            eprintln!("{:?}", miette::Report::new(error));
            ExitCode::FAILURE
        }
    }
}

/// Install the handler that renders miette's diagnostics.
///
/// `--verbose` (or `RUST_BACKTRACE`, so a bug report already carries it)
/// prints the full cause chain; otherwise only the primary diagnostic
/// shows, since a source error the user did not ask for is noise more
/// often than it is the answer. The handler detects color with
/// `console-colors`, so it follows `--color` and `--no-color`, then `NO_COLOR`,
/// `FORCE_COLOR` and `TERM=dumb`, like `--help` does.
fn install_diagnostic_handler(verbose: bool) {
    // Installing only fails when a handler already exists, and `main` calls
    // this once, before any report is created.
    let _ = ConsoleHandler::builder().causes(verbose).build().install();
}
