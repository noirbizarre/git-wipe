//! Detecting whether a pid embedded in a worktree lock reason is still alive.
//!
//! Locking tools commonly stamp a pid into the `--reason` they pass to
//! `git worktree lock`, but there is no single agreed-upon format. This module
//! extracts a plausible pid from a free-form reason string and checks whether
//! that process is still running, so [`crate::cleaner`] can tell a *stale*
//! lock (owner gone) from a *held* one (owner still there) or an *opaque* one
//! (no pid to check at all).

#[cfg(windows)]
use std::process::Command;

/// Extract a process id from a free-form lock reason string.
///
/// Looks for a `pid` token (case-insensitive) that is not itself part of a
/// longer word — the character right before it, if any, must not be ASCII
/// alphabetic, so `rapid=1234` does not match but `owner-pid=1234` does —
/// followed by zero or more of `:`, `=` or whitespace, then one or more
/// digits. Matches `pid=1234`, `pid: 1234`, `PID 1234`, `owner-pid=1234` and
/// `pid1234`. Returns `None` when no such token is found, or when the digits
/// found do not fit in a `u32`.
pub fn extract_pid(reason: &str) -> Option<u32> {
    let bytes = reason.as_bytes();
    let lower = reason.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();

    let mut search_from = 0;
    while search_from + 3 <= lower_bytes.len() {
        let Some(rel_idx) = lower_bytes[search_from..]
            .windows(3)
            .position(|w| w == b"pid")
        else {
            break;
        };
        let idx = search_from + rel_idx;
        search_from = idx + 3;

        let preceded_by_letter = idx > 0 && (bytes[idx - 1] as char).is_ascii_alphabetic();
        if preceded_by_letter {
            continue;
        }

        let mut i = idx + 3;
        while i < bytes.len() && matches!(bytes[i], b':' | b'=' | b' ' | b'\t') {
            i += 1;
        }
        let digits_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i > digits_start
            && let Ok(pid) = reason[digits_start..i].parse::<u32>()
        {
            return Some(pid);
        }
    }

    None
}

/// Whether `pid` is currently a running process.
///
/// `None` means liveness could not be determined on this platform or in this
/// environment. Callers must treat `None` the same as "alive" — the
/// conservative choice, since acting on a lock we cannot confirm is dead would
/// risk destroying a worktree someone is still using.
#[cfg(unix)]
pub fn pid_is_alive(pid: u32) -> Option<bool> {
    // Zero identifies a process group; out-of-range values cannot identify an
    // OS process. Never cast them to negative group IDs accidentally.
    if pid == 0 {
        return None;
    }
    let Ok(raw) = i32::try_from(pid) else {
        return Some(false);
    };
    let pid = rustix::process::Pid::from_raw(raw)?;
    probe_liveness(rustix::process::test_kill_process(pid))
}

#[cfg(unix)]
fn probe_liveness(result: rustix::io::Result<()>) -> Option<bool> {
    match result {
        Ok(()) | Err(rustix::io::Errno::PERM) => Some(true),
        Err(rustix::io::Errno::SRCH) => Some(false),
        // Resource, syscall and permission-inspection failures are not death.
        Err(_) => None,
    }
}

#[cfg(windows)]
pub fn pid_is_alive(pid: u32) -> Option<bool> {
    let out = Command::new("tasklist")
        // An unfiltered CSV inventory avoids localized no-match messages.
        .args(["/NH", "/FO", "CSV"])
        .output()
        .ok()?;
    tasklist_liveness(out.status.success(), &out.stdout, pid)
}

#[cfg(any(windows, test))]
fn tasklist_liveness(success: bool, stdout: &[u8], pid: u32) -> Option<bool> {
    if !success {
        return None;
    }
    let mut seen = false;
    // Only the PID column is ASCII. Process names may use the Windows code
    // page, so decoding the whole inventory as UTF-8 would reject valid probes.
    for line in stdout
        .split(|b| *b == b'\n')
        .filter(|line| line.iter().any(|b| !b.is_ascii_whitespace()))
    {
        let delimiter = line.windows(3).position(|w| w == b"\",\"")?;
        let rest = &line[delimiter + 3..];
        let end = rest.iter().position(|b| *b == b'"')?;
        let found = std::str::from_utf8(&rest[..end])
            .ok()?
            .parse::<u32>()
            .ok()?;
        if found == pid {
            return Some(true);
        }
        seen = true;
    }
    // Empty or malformed output is not evidence that a process disappeared.
    seen.then_some(false)
}

#[cfg(not(any(unix, windows)))]
pub fn pid_is_alive(_pid: u32) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_or_unparsable_windows_probes_never_confirm_death() {
        let inventory = b"\"image,with,commas\xff.exe\",\"42\",\"Console\",\"1\",\"100 K\"\r\n";
        assert_eq!(tasklist_liveness(true, inventory, 42), Some(true));
        assert_eq!(tasklist_liveness(true, inventory, 43), Some(false));
        assert_eq!(tasklist_liveness(false, inventory, 43), None);
        assert_eq!(tasklist_liveness(true, b"", 43), None);
        assert_eq!(tasklist_liveness(true, b"malformed response", 43), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_definite_absence_marks_a_lock_owner_dead() {
        use rustix::io::Errno;
        assert_eq!(probe_liveness(Ok(())), Some(true));
        assert_eq!(probe_liveness(Err(Errno::PERM)), Some(true));
        assert_eq!(probe_liveness(Err(Errno::SRCH)), Some(false));
        assert_eq!(probe_liveness(Err(Errno::IO)), None);
        assert_eq!(pid_is_alive(0), None);
    }

    #[test]
    fn a_pid_after_an_equals_sign_is_extracted() {
        assert_eq!(extract_pid("pid=1234"), Some(1234));
    }

    #[test]
    fn a_pid_after_a_colon_and_space_is_extracted() {
        assert_eq!(extract_pid("pid: 1234"), Some(1234));
    }

    #[test]
    fn a_pid_after_an_uppercase_token_is_extracted() {
        assert_eq!(extract_pid("PID 1234"), Some(1234));
    }

    #[test]
    fn a_pid_after_a_prefixed_token_is_extracted() {
        assert_eq!(extract_pid("owner-pid=1234"), Some(1234));
    }

    #[test]
    fn a_pid_directly_after_the_token_is_extracted() {
        assert_eq!(extract_pid("pid1234"), Some(1234));
    }

    #[test]
    fn a_pid_inside_a_longer_reason_is_extracted() {
        assert_eq!(
            extract_pid("locked by agent-session pid=4242 on host x"),
            Some(4242)
        );
    }

    #[test]
    fn extract_pid_rejects_part_of_a_longer_word() {
        assert_eq!(extract_pid("rapid=1234"), None);
    }

    #[test]
    fn a_reason_without_a_pid_yields_none() {
        assert_eq!(extract_pid("do not touch"), None);
    }

    #[test]
    fn a_pid_token_without_digits_yields_none() {
        assert_eq!(extract_pid("pid=unknown"), None);
    }

    #[test]
    fn an_empty_reason_yields_no_pid() {
        assert_eq!(extract_pid(""), None);
    }

    #[test]
    fn pid_is_alive_of_current_process() {
        assert_eq!(pid_is_alive(std::process::id()), Some(true));
    }

    #[test]
    fn pid_is_alive_of_a_pid_beyond_any_real_pid_max() {
        // Far beyond any real OS's pid_max (Linux: 4194304 by default even at
        // its highest configurable ceiling; macOS/BSD/Windows are far lower),
        // so this is guaranteed dead without spawning and reaping a process.
        assert_eq!(pid_is_alive(4_000_000_000), Some(false));
    }
}
