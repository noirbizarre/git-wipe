//! Configuration scope and literal-value contracts, isolated from user settings.

use assert_cmd::Command;
use std::path::PathBuf;
use std::process::Command as GitCommand;
use tempfile::TempDir;

struct Sandbox {
    home: TempDir,
    repo: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let repo = home.path().join("repo");
        assert!(
            GitCommand::new("git")
                .arg("init")
                .arg(&repo)
                .output()
                .unwrap()
                .status
                .success()
        );
        Self { home, repo }
    }

    fn command(&self, in_repo: bool) -> Command {
        let mut command = Command::new(assert_cmd::cargo::cargo_bin!("git-wipe"));
        command
            .current_dir(if in_repo {
                &self.repo
            } else {
                self.home.path()
            })
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", self.home.path().join("xdg"))
            .env("GIT_CONFIG_GLOBAL", self.home.path().join("global"))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn run(&self, in_repo: bool, args: &[&str]) -> Vec<u8> {
        self.command(in_repo)
            .args(args)
            .assert()
            .success()
            .get_output()
            .stdout
            .clone()
    }

    fn json(&self, in_repo: bool, args: &[&str]) -> serde_json::Value {
        let mut args = args.to_vec();
        args.push("--json");
        serde_json::from_slice(&self.run(in_repo, &args)).unwrap()
    }
}

#[test]
fn invalid_glob_edits_fail_before_mutating_either_scope() {
    let sandbox = Sandbox::new();
    for global in [false, true] {
        for key in ["protected", "ignore"] {
            let mut args = vec!["config", "set", key, "release/*"];
            if global {
                args.push("--global");
            }
            sandbox.run(true, &args);
            let source = if global {
                sandbox.home.path().join("global")
            } else {
                sandbox.repo.join(".git/config")
            };
            let before = std::fs::read(&source).unwrap();
            for action in ["set", "add"] {
                // A trailing backslash is a valid separator on Windows; these
                // syntax errors must be rejected by globset on every platform.
                for pattern in ["[", "{main,release", "[z-a]"] {
                    let mut args = vec!["config", action, key, pattern];
                    if global {
                        args.push("--global");
                    }
                    sandbox
                        .command(true)
                        .args(&args)
                        .assert()
                        .failure()
                        .stderr(predicates::str::contains("invalid branch glob"));
                    assert_eq!(std::fs::read(&source).unwrap(), before);
                }
            }
        }
    }
}

#[test]
fn complex_glob_edits_remain_consumable_by_runtime_filters() {
    let sandbox = Sandbox::new();
    std::fs::write(sandbox.repo.join("README.md"), "fixture").unwrap();
    for args in [
        vec!["add", "README.md"],
        vec![
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-m",
            "fixture",
        ],
    ] {
        assert!(
            GitCommand::new("git")
                .current_dir(&sandbox.repo)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    for key in ["protected", "ignore"] {
        for (action, pattern) in [("set", "{main,release/**}"), ("add", "feature/[a-z]?*")] {
            sandbox.run(true, &["config", action, key, pattern]);
        }
    }
    // Status constructs the real branch filter, rather than merely displaying raw values.
    sandbox.run(true, &["status", "--json"]);
}

#[test]
fn setup_reports_invalid_existing_values_without_replacing_local_or_global_config() {
    for global in [false, true] {
        let sandbox = Sandbox::new();
        let source = if global {
            sandbox.home.path().join("global")
        } else {
            sandbox.repo.join(".git/config")
        };
        let mut content = std::fs::read_to_string(&source).unwrap_or_default();
        content.push_str("\n[wipe]\nprotected = release/*\njobs = invalid\nignorelocks = off\n");
        std::fs::write(&source, &content).unwrap();
        let before = std::fs::read(sandbox.repo.join(".git/config")).unwrap();
        sandbox
            .command(true)
            .args(["setup", "--no-color"])
            .assert()
            .failure()
            .stderr(predicates::str::contains("wipe.jobs"))
            .stderr(predicates::str::contains("git wipe config set"));
        assert_eq!(std::fs::read_to_string(&source).unwrap(), content);
        assert_eq!(
            std::fs::read(sandbox.repo.join(".git/config")).unwrap(),
            before
        );
    }
}

#[test]
fn all_global_actions_work_outside_a_repository_and_preserve_local_overrides() {
    let sandbox = Sandbox::new();
    sandbox.run(false, &["config", "set", "--global", "effort", "3"]);
    sandbox.run(true, &["config", "set", "effort", "1"]);
    assert_eq!(sandbox.run(true, &["config", "get", "effort"]), b"1\n");
    assert_eq!(
        sandbox.run(true, &["config", "get", "--global", "effort"]),
        b"3\n"
    );
    assert_eq!(
        sandbox.run(false, &["config", "--global", "get", "wipe.effort"]),
        b"3\n"
    );

    sandbox.run(false, &["config", "add", "--global", "protected", "main"]);
    sandbox.run(
        false,
        &["config", "add", "--global", "protected", "release/*"],
    );
    sandbox.run(true, &["config", "add", "protected", "local"]);
    sandbox.run(
        false,
        &["config", "remove", "--global", "protected", "release/*"],
    );
    assert_eq!(
        sandbox.run(true, &["config", "get", "--all", "protected"]),
        b"main\nlocal\n"
    );

    let global = sandbox.json(false, &["config", "list", "--global"]);
    assert_eq!(global["effort"], 3);
    assert_eq!(global["protected"], serde_json::json!(["main"]));
    let local = sandbox.json(true, &["config", "list"]);
    assert_eq!(local["effort"], 1);
    assert_eq!(local["protected"], serde_json::json!(["main", "local"]));
    sandbox.run(true, &["config", "set", "protected", "replacement"]);
    assert_eq!(
        sandbox.run(true, &["config", "get", "--all", "protected"]),
        b"main\nreplacement\n"
    );
    sandbox.run(true, &["config", "unset", "protected"]);
    assert_eq!(
        sandbox.run(true, &["config", "get", "--all", "protected"]),
        b"main\n"
    );

    sandbox.run(false, &["config", "unset", "--global", "effort"]);
    sandbox
        .command(false)
        .args(["config", "get", "--global", "effort"])
        .assert()
        .code(1)
        .stdout("")
        .stderr("");
    assert_eq!(sandbox.run(true, &["config", "get", "effort"]), b"1\n");
    sandbox.run(false, &["config", "remove", "--global", "ignore", "absent"]);
    sandbox.run(false, &["config", "unset", "--global", "ignore"]);
}

#[test]
fn config_values_roundtrip_empty_multiline_whitespace_and_literal_duplicates() {
    let sandbox = Sandbox::new();
    for value in [
        "",
        " line one\nline two \n",
        ".*",
        "release/*",
        ".*",
        "last",
    ] {
        sandbox.run(false, &["config", "add", "--global", "protected", value]);
    }
    let values = sandbox.json(false, &["config", "get", "--global", "--all", "protected"]);
    assert_eq!(
        values["values"],
        serde_json::json!([
            "",
            " line one\nline two \n",
            ".*",
            "release/*",
            ".*",
            "last"
        ])
    );
    assert_eq!(
        sandbox.run(false, &["config", "get", "--global", "protected"]),
        b"last\n"
    );
    sandbox.run(false, &["config", "remove", "--global", "protected", ".*"]);
    sandbox.run(
        false,
        &["config", "remove", "--global", "protected", "release/*"],
    );
    let values = sandbox.json(false, &["config", "get", "--global", "--all", "protected"]);
    assert_eq!(
        values["values"],
        serde_json::json!(["", " line one\nline two \n", "last"])
    );
    for value in ["", " line one\nline two \n"] {
        sandbox.run(false, &["config", "remove", "--global", "protected", value]);
    }
    assert_eq!(
        sandbox.run(false, &["config", "get", "--global", "--all", "protected"]),
        b"last\n"
    );
    sandbox.run(false, &["config", "set", "--global", "protected", ""]);
    assert_eq!(
        sandbox.run(false, &["config", "get", "--global", "protected"]),
        b"\n"
    );
    let value = sandbox.json(false, &["config", "get", "--global", "protected"]);
    assert_eq!(value["status"], "success");
    assert_eq!(value["values"], serde_json::json!([""]));
    sandbox.run(false, &["config", "add", "--global", "jobs", "2"]);
    sandbox.run(false, &["config", "add", "--global", "jobs", "3"]);
    sandbox.run(false, &["config", "set", "--global", "jobs", "4"]);
    assert_eq!(
        sandbox.run(false, &["config", "get", "--global", "--all", "jobs"]),
        b"4\n"
    );
}

#[test]
fn absent_gets_exit_one_and_json_errors_keep_the_action_key_and_scope() {
    let sandbox = Sandbox::new();
    for all in [false, true] {
        let mut args = vec!["config", "get", "--global", "effort"];
        if all {
            args.push("--all");
        }
        sandbox
            .command(false)
            .args(&args)
            .assert()
            .code(1)
            .stdout("")
            .stderr("");
        args.push("--json");
        let output = sandbox
            .command(false)
            .args(&args)
            .assert()
            .code(1)
            .stderr("")
            .get_output()
            .stdout
            .clone();
        let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(value["status"], "missing");
        assert_eq!(value["action"], "get");
        assert_eq!(value["target"], "wipe.effort");
        assert_eq!(value["scope"], "global");
        assert_eq!(value["values"], serde_json::json!([]));
    }
    let output = sandbox
        .command(false)
        .args(["config", "get", "--global", "unrelated.key", "--json"])
        .assert()
        .failure()
        .stderr("")
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(value["status"], "error");
    assert_eq!(value["action"], "get");
    assert_eq!(value["target"], "unrelated.key");
    assert_eq!(value["scope"], "global");
    sandbox
        .command(false)
        .args(["config", "get", "effort"])
        .assert()
        .failure();
}

#[test]
fn branch_flags_preserve_subsection_names_and_resolve_scope_overrides() {
    let sandbox = Sandbox::new();
    for suffix in ["wipe-protected", "wipe-ignored"] {
        let key = format!("branch.Feature/v1.2.{suffix}");
        sandbox.run(false, &["config", "set", "--global", &key, "true"]);
        sandbox.run(true, &["config", "set", &key, "false"]);
        assert_eq!(sandbox.run(true, &["config", "get", &key]), b"false\n");
    }
    let report = sandbox.json(true, &["config", "list"]);
    assert_eq!(report["branch_protected"], serde_json::json!([]));
    assert_eq!(report["branch_ignored"], serde_json::json!([]));
    let report = sandbox.json(false, &["config", "list", "--global"]);
    assert_eq!(
        report["branch_protected"],
        serde_json::json!(["Feature/v1.2"])
    );
    assert_eq!(
        report["branch_ignored"],
        serde_json::json!(["Feature/v1.2"])
    );
    sandbox
        .command(false)
        .args(["config", "list", "--global"])
        .assert()
        .success()
        .stderr(predicates::str::contains("branch protected: Feature/v1.2"));
    sandbox.run(
        true,
        &["config", "unset", "branch.Feature/v1.2.wipe-protected"],
    );
    let report = sandbox.json(true, &["config", "list"]);
    assert_eq!(
        report["branch_protected"],
        serde_json::json!(["Feature/v1.2"])
    );
    sandbox
        .command(true)
        .args(["config", "set", "branch.Feature/v1.2.wipe-ignored", "maybe"])
        .assert()
        .failure();
    for key in [
        "branch..wipe-protected",
        "core.editor",
        "wipe.unknown",
        "branch.main.remote",
    ] {
        sandbox
            .command(true)
            .args(["config", "set", key, "true"])
            .assert()
            .failure();
    }
    std::fs::write(
        sandbox.home.path().join("global"),
        "[branch \"Valueless\"]\nwipe-protected\nwipe-ignored =\n",
    )
    .unwrap();
    let report = sandbox.json(false, &["config", "list", "--global"]);
    assert_eq!(report["branch_protected"], serde_json::json!(["Valueless"]));
    assert_eq!(report["branch_ignored"], serde_json::json!([]));
}

#[test]
fn remote_deletion_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("noremote", "no_remote");
}

#[test]
fn lock_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("ignorelocks", "ignore_locks");
}

#[test]
fn busy_check_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("checkbusy", "check_busy");
}

#[test]
fn the_removed_worktrunk_setting_is_refused_instead_of_being_stored_without_effect() {
    let sandbox = Sandbox::new();
    sandbox
        .command(true)
        .args(["config", "set", "worktrunk", "true"])
        .assert()
        .failure()
        .stderr(predicates::str::contains("unknown configuration key"));
}

#[test]
fn forge_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("forge", "forge");
}

#[test]
fn branch_protection_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("branch.main.wipe-protected", "branch_protected");
}

#[test]
fn branch_ignore_booleans_are_canonicalized_and_reload_across_scopes() {
    assert_boolean_round_trips("branch.main.wipe-ignored", "branch_ignored");
}

// Separate settings get separate nextest budgets: the full subprocess matrix
// in one test exceeded Windows CI's timeout even when every assertion passed.
fn assert_boolean_round_trips(key: &str, field: &str) {
    let sandbox = Sandbox::new();
    for global in [false, true] {
        for action in ["set", "add"] {
            for (value, expected) in [
                (" true ", true),
                ("false ", false),
                ("\tyes", true),
                (" on\n", true),
                (" OFF\t", false),
                (" No ", false),
                (" 1 ", true),
                ("\n0\t", false),
            ] {
                // Each iteration tests the selected scope without an earlier local override.
                sandbox.run(true, &["config", "unset", key]);
                let mut args = vec!["config", action, key, value];
                if global {
                    args.push("--global");
                }
                sandbox.run(true, &args);
                let mut get = vec!["config", "get", key];
                let mut list = vec!["config", "list"];
                if global {
                    get.push("--global");
                    list.push("--global");
                }
                assert_eq!(
                    sandbox.run(true, &get),
                    if expected {
                        b"true\n".as_slice()
                    } else {
                        b"false\n".as_slice()
                    }
                );
                let report = sandbox.json(true, &list);
                let expected = if key.starts_with("branch.") {
                    if expected {
                        serde_json::json!(["main"])
                    } else {
                        serde_json::json!([])
                    }
                } else if key == "forge" {
                    serde_json::json!(if expected { "true" } else { "false" })
                } else {
                    serde_json::json!(expected)
                };
                assert_eq!(
                    report[field], expected,
                    "{key}={value:?} ({action}, global={global})"
                );
            }
        }
    }
}

#[test]
fn an_empty_global_summary_recommends_a_global_edit_outside_repositories() {
    let sandbox = Sandbox::new();
    sandbox
        .command(false)
        .args(["config", "list", "--global"])
        .assert()
        .success()
        .stderr(predicates::str::contains(
            "git wipe config set --global effort 2",
        ));
}

#[test]
fn remote_edits_never_change_the_separate_deletion_preference() {
    let sandbox = Sandbox::new();
    sandbox.run(false, &["config", "set", "--global", "noremote", "true"]);
    for action in ["set", "add", "remove"] {
        sandbox.run(false, &["config", action, "--global", "remote", "origin"]);
        sandbox.run(true, &["config", action, "remote", "upstream"]);
        assert_eq!(sandbox.run(true, &["config", "get", "noremote"]), b"true\n");
    }
}

#[test]
fn a_locked_global_config_reports_failure_without_losing_existing_values() {
    let sandbox = Sandbox::new();
    sandbox.run(false, &["config", "set", "--global", "effort", "2"]);
    std::fs::write(sandbox.home.path().join("global.lock"), "locked").unwrap();
    sandbox
        .command(false)
        .args(["config", "set", "--global", "effort", "3"])
        .assert()
        .failure();
    assert_eq!(
        sandbox.run(false, &["config", "get", "--global", "effort"]),
        b"2\n"
    );
}

#[test]
fn config_help_contains_examples_without_analysis_flags_or_removed_commands() {
    let sandbox = Sandbox::new();
    for action in [
        None,
        Some("set"),
        Some("get"),
        Some("add"),
        Some("remove"),
        Some("unset"),
        Some("list"),
    ] {
        let mut args = vec!["config"];
        args.extend(action);
        args.push("--help");
        let text = String::from_utf8(sandbox.run(false, &args)).unwrap();
        for flag in [
            "--effort",
            "--jobs",
            "--min-age",
            "--min-size",
            "--size",
            "--forge",
            "--check-busy",
            "--no-ignore-locks",
        ] {
            assert!(!text.contains(flag), "{args:?}: {text}");
        }
        assert!(text.contains("--global"));
        assert!(text.contains("--json"));
        assert!(text.contains("--no-color"));
        if action == Some("set") {
            assert!(text.contains("branch.main.wipe-protected"));
            assert!(text.contains("config add protected"));
        }
    }
    for action in [
        "add-protected",
        "remove-protected",
        "add-ignore",
        "remove-ignore",
        "add-remote",
        "remove-remote",
        "add-forge-repo",
        "remove-forge-repo",
        "protect",
        "unprotect",
        "ignore",
        "unignore",
    ] {
        sandbox
            .command(true)
            .args(["config", action, "main"])
            .assert()
            .code(2);
    }
}
