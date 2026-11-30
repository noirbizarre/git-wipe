//! Best-effort cwd protection, collected once rather than once per checkout.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub comm: String,
    parent: u32,
    cwd: Option<PathBuf>,
    lsof_literal_cwd: Option<PathBuf>,
    interactive_shell: bool,
}

#[derive(Debug, Default)]
pub struct Snapshot(Vec<Process>);

impl Snapshot {
    pub fn collect(enabled: bool) -> Self {
        Self::collect_with(enabled, collect)
    }

    fn collect_with(enabled: bool, collector: impl FnOnce() -> Vec<Process>) -> Self {
        if !enabled {
            return Self::default();
        }
        Self::excluding_ancestry(collector(), std::process::id())
    }

    fn excluding_ancestry(mut processes: Vec<Process>, own_pid: u32) -> Self {
        let parents: HashMap<_, _> = processes.iter().map(|p| (p.pid, p.parent)).collect();
        let mut ignored = HashSet::new();
        let mut pid = own_pid;
        // Missing parents and PID cycles can occur in incomplete/racing snapshots.
        while pid != 0 && ignored.insert(pid) {
            pid = parents.get(&pid).copied().unwrap_or(0);
        }
        processes.retain(|p| !ignored.contains(&p.pid) && !p.interactive_shell);
        processes.sort_by_key(|p| p.pid);
        Self(processes)
    }

    pub fn busy(&self, path: &Path) -> Option<&Process> {
        let root = normalize(path);
        self.0.iter().find(|p| {
            p.cwd
                .iter()
                .chain(&p.lsof_literal_cwd)
                .any(|cwd| cwd.starts_with(&root))
        })
    }
}

fn normalize(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(any(unix, test))]
fn interactive_shell(comm: &str, args: &[&str], terminal: bool) -> bool {
    let name = comm
        .rsplit('/')
        .next()
        .unwrap_or(comm)
        .trim_start_matches('-');
    if !matches!(
        name,
        "sh" | "bash" | "dash" | "zsh" | "fish" | "nu" | "ksh" | "tcsh" | "csh"
    ) {
        return false;
    }
    // A shell running a script or -c command is work, not a parked terminal.
    let mut interactive = false;
    let mut options = args.iter().skip(1);
    while let Some(arg) = options.next() {
        match *arg {
            "--interactive" => {
                interactive = true;
                continue;
            }
            "--login" | "--noprofile" | "--norc" | "--noediting" | "--posix" | "--restricted"
            | "--verbose" | "--debugger" | "--no-config" | "--private" | "--no-config-file"
            | "--no-history" | "--no-std-lib" => continue,
            // Startup/option operands are not script names. Consume only known
            // operand-taking options so an actual script is never exempted.
            "--rcfile" | "--init-file" | "-o" | "-O" => {
                if options.next().is_none() {
                    return false;
                }
                continue;
            }
            _ if arg.starts_with("--rcfile=") || arg.starts_with("--init-file=") => continue,
            _ => {}
        }
        if !arg.starts_with('-') || arg.starts_with("--") || arg.contains('c') {
            return false;
        }
        interactive |= arg.contains('i');
    }
    interactive || terminal
}

#[cfg(target_os = "linux")]
fn collect() -> Vec<Process> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let path = entry.path();
            let stat = std::fs::read_to_string(path.join("stat")).ok()?;
            // comm may contain spaces and parentheses; the final ')' ends it.
            let end = stat.rfind(')')?;
            let fields: Vec<_> = stat[end + 1..].split_whitespace().collect();
            let parent = fields.get(1)?.parse().ok()?;
            let terminal = *fields.get(4)? != "0";
            let comm = std::fs::read_to_string(path.join("comm"))
                .ok()?
                .trim_end()
                .to_owned();
            let cmdline = std::fs::read(path.join("cmdline")).unwrap_or_default();
            let cmdline = String::from_utf8_lossy(&cmdline);
            let args: Vec<_> = cmdline.split('\0').filter(|s| !s.is_empty()).collect();
            Some(Process {
                pid,
                parent,
                interactive_shell: !args.is_empty() && interactive_shell(&comm, &args, terminal),
                comm,
                lsof_literal_cwd: None,
                cwd: std::fs::read_link(path.join("cwd"))
                    .ok()
                    .map(|p| normalize(&p)),
            })
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn collect() -> Vec<Process> {
    collect_lsof()
}

#[cfg(any(all(test, unix), all(unix, not(target_os = "linux"))))]
fn collect_lsof() -> Vec<Process> {
    let Ok(child) = std::process::Command::new("lsof")
        .args(["-a", "-d", "cwd", "-F0pcRfn"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let collector_pid = child.id();
    let Ok(output) = child.wait_with_output() else {
        return Vec::new();
    };
    // lsof can return nonzero for inaccessible processes while supplying useful records.
    let mut processes = parse_lsof(&output.stdout);
    // lsof observes its own inherited cwd; the short-lived collector is not work.
    processes.retain(|process| process.pid != collector_pid);
    // One bulk query supplies argv/tty evidence and parents lacking cwd access.
    if let Ok(metadata) = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,tty=,comm=,args="])
        .output()
    {
        merge_ps(&mut processes, &String::from_utf8_lossy(&metadata.stdout));
    }
    processes
}

#[cfg(not(unix))]
fn collect() -> Vec<Process> {
    Vec::new()
}

#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn parse_lsof(bytes: &[u8]) -> Vec<Process> {
    let mut processes: Vec<Process> = Vec::new();
    let mut current = None;
    for field in bytes.split(|b| *b == 0) {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        let Some((&kind, value)) = field.split_first() else {
            continue;
        };
        let value = String::from_utf8_lossy(value);
        if kind == b'p' {
            // A malformed PID must not attach subsequent fields to the previous PID.
            current = None;
            if let Ok(pid) = value.parse() {
                processes.push(Process {
                    pid,
                    parent: 0,
                    comm: String::new(),
                    cwd: None,
                    lsof_literal_cwd: None,
                    interactive_shell: false,
                });
                current = Some(processes.len() - 1);
            }
        } else if let Some(index) = current {
            let process = &mut processes[index];
            match kind {
                b'R' => process.parent = value.parse().unwrap_or(0),
                b'c' => {
                    process.comm = value.into_owned();
                    // lsof has no argv/tty evidence; known shell records are refined below.
                }
                b'n' => {
                    // Even -F0 escapes control/non-ASCII bytes. Keep the literal
                    // interpretation too: lsof does not disambiguate literal \\n.
                    process.lsof_literal_cwd = Some(normalize(Path::new(value.as_ref())));
                    let decoded = decode_lsof_name(value.as_bytes());
                    process.cwd = Some(normalize(Path::new(
                        String::from_utf8_lossy(&decoded).as_ref(),
                    )));
                }
                _ => {}
            }
        }
    }
    processes
}

#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn decode_lsof_name(bytes: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let remaining = &bytes[index..];
        let escape = match remaining {
            [b'\\', b'b', ..] => Some((8, 2)),
            [b'\\', b'f', ..] => Some((12, 2)),
            [b'\\', b'r', ..] => Some((b'\r', 2)),
            [b'\\', b'n', ..] => Some((b'\n', 2)),
            [b'\\', b't', ..] => Some((b'\t', 2)),
            [b'\\', b'x', high, low, ..] => char::from(*high)
                .to_digit(16)
                .zip(char::from(*low).to_digit(16))
                .map(|(high, low)| (((high << 4) | low) as u8, 4)),
            [b'^', value @ b'@'..=b'_', ..] => Some((value - b'@', 2)),
            [b'^', b'?', ..] => Some((127, 2)),
            _ => None,
        };
        let (byte, consumed) = escape.unwrap_or((bytes[index], 1));
        decoded.push(byte);
        index += consumed;
    }
    decoded
}

#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn merge_ps(processes: &mut Vec<Process>, output: &str) {
    let mut positions: HashMap<_, _> = processes
        .iter()
        .enumerate()
        .map(|(i, p)| (p.pid, i))
        .collect();
    for line in output.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.len() < 5 {
            continue;
        }
        let (Ok(pid), Ok(parent)) = (fields[0].parse(), fields[1].parse()) else {
            continue;
        };
        let index = *positions.entry(pid).or_insert_with(|| {
            processes.push(Process {
                pid,
                parent,
                comm: fields[3].into(),
                cwd: None,
                lsof_literal_cwd: None,
                interactive_shell: false,
            });
            processes.len() - 1
        });
        let process = &mut processes[index];
        process.parent = parent;
        process.interactive_shell = interactive_shell(
            fields[3],
            &fields[4..],
            !matches!(fields[2], "?" | "??" | "-"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_collection_never_reads_the_process_table() {
        let snapshot = Snapshot::collect_with(false, || panic!("unexpected scan"));
        assert!(snapshot.0.is_empty());
    }

    #[test]
    fn a_snapshot_is_reused_for_every_worktree() {
        let calls = std::cell::Cell::new(0);
        let snapshot = Snapshot::collect_with(true, || {
            calls.set(calls.get() + 1);
            Vec::new()
        });
        for i in 0..25 {
            assert!(
                snapshot
                    .busy(Path::new(&format!("/worktree-{i}")))
                    .is_none()
            );
        }
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn ancestry_and_interactive_shells_are_excluded_but_children_remain() {
        let process = |pid, parent, shell| Process {
            pid,
            parent,
            comm: "worker".into(),
            cwd: Some("/repo/wt/sub".into()),
            lsof_literal_cwd: None,
            interactive_shell: shell,
        };
        let snapshot = Snapshot::excluding_ancestry(
            vec![
                process(1, 0, false),
                process(2, 1, false),
                process(3, 2, true),
                process(4, 3, false),
            ],
            2,
        );
        assert_eq!(snapshot.busy(Path::new("/repo/wt")).unwrap().pid, 4);
        assert!(snapshot.busy(Path::new("/repo/w")).is_none());
    }

    #[test]
    fn script_shells_are_not_mistaken_for_idle_terminals() {
        assert!(interactive_shell("zsh", &["zsh"], true));
        assert!(interactive_shell("bash", &["bash", "-i"], false));
        assert!(!interactive_shell("sh", &["sh", "-c", "sleep 60"], true));
        assert!(!interactive_shell("bash", &["bash", "build.sh"], true));
        assert!(interactive_shell(
            "bash",
            &["bash", "--noprofile", "--norc"],
            true
        ));
        assert!(interactive_shell("bash", &["bash", "--norc", "-i"], false));
        assert!(interactive_shell(
            "bash",
            &["bash", "--rcfile", "startup", "-i"],
            false
        ));
        assert!(!interactive_shell(
            "bash",
            &["bash", "--norc", "build.sh"],
            true
        ));
        assert!(!interactive_shell(
            "bash",
            &["bash", "--rcfile", "startup", "-c", "build"],
            true
        ));
    }

    #[test]
    fn lsof_fields_preserve_spaces_and_parent_identity() {
        let mut processes = parse_lsof(b"p42\0R7\0csleep\0\nfcwd\0n/repo/a b\0\n");
        assert_eq!(processes[0].parent, 7);
        assert_eq!(processes[0].cwd.as_deref(), Some(Path::new("/repo/a b")));
        merge_ps(
            &mut processes,
            "42 7 ?? sleep sleep 60\n7 1 ttys001 /bin/zsh -zsh\n",
        );
        assert!(!processes[0].interactive_shell);
        assert!(processes[1].interactive_shell);
    }

    // lsof reports Unix paths; Windows treats the literal backslashes as separators.
    #[cfg(unix)]
    #[test]
    fn lsof_escaped_names_protect_control_unicode_and_literal_escape_paths() {
        let snapshot = Snapshot(parse_lsof(
            b"p42\0R7\0csleep\0\nfcwd\0n/repo/ tab\\t-\\xc3\\xa9\\n/sub\0\n",
        ));
        assert_eq!(
            snapshot.busy(Path::new("/repo/ tab\t-é\n")).unwrap().pid,
            42
        );
        assert_eq!(
            snapshot
                .busy(Path::new(r"/repo/ tab\t-\xc3\xa9\n"))
                .unwrap()
                .pid,
            42
        );
        assert!(snapshot.busy(Path::new("/repo/ tab")).is_none());
        assert_eq!(
            decode_lsof_name(br"\b\f\r^A^?\xzz\q"),
            b"\x08\x0c\r\x01\x7f\\xzz\\q"
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "freebsd"))]
    #[test]
    fn a_live_sleep_is_detected_in_a_fixture_worktree() {
        // Native fallback CI must exercise lsof rather than silently skip it.
        #[cfg(not(target_os = "linux"))]
        std::process::Command::new("lsof")
            .arg("-v")
            .output()
            .expect("live fallback tests require lsof");
        struct Child(std::process::Child);
        impl Drop for Child {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let (dir, _git, _) = crate::test_helpers::init_repo_with_locked_worktree().unwrap();
        // Exercise actual lsof escaping, including under Linux's fallback check.
        let path = dir.path().join(" tab\t-é\nnewline \n");
        std::fs::create_dir(&path).unwrap();
        // spawn returns after exec, so cwd is already established without a delay.
        let child = Child(
            std::process::Command::new("sleep")
                .arg("60")
                .current_dir(&path)
                .spawn()
                .unwrap(),
        );
        let snapshot = Snapshot::collect(true);
        let process = snapshot.busy(&path).unwrap();
        assert_eq!(process.pid, child.0.id());
        assert_eq!(process.comm, "sleep");
        #[cfg(target_os = "linux")]
        if std::process::Command::new("lsof")
            .arg("-v")
            .output()
            .is_ok()
        {
            let fallback = Snapshot::excluding_ancestry(collect_lsof(), std::process::id());
            assert_eq!(fallback.busy(&path).unwrap().pid, child.0.id());
        }
    }

    #[test]
    fn malformed_lsof_records_do_not_reassign_the_previous_process_cwd() {
        let processes =
            parse_lsof(b"p42\0R7\0csleep\0\nfcwd\0n/repo/first\0\npinvalid\0n/repo/wrong\0");
        assert_eq!(processes.len(), 1);
        assert_eq!(processes[0].cwd.as_deref(), Some(Path::new("/repo/first")));
    }
}
