//! Wipe out merged local branches and worktrees
//!
//! This library retains the template's error and entry-point scaffolding.
//! The cleanup engine currently belongs to the binary's modules; it is not
//! exposed through this library. Integration tests exercise the binary.

#![warn(missing_docs)]

pub mod error;

pub use error::{Error, Result};

/// Placeholder entry point retained from the template; currently always succeeds.
pub fn run() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_with_nothing_to_do_succeeds() {
        assert!(run().is_ok());
    }
}
