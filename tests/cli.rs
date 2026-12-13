use std::process::Command;

/// The adjacent-structure guard source `tests/diagnostics-stage.rs` already
/// pins: two top-level statements on one line, which the pinned grammar refuses.
const ADJACENT: &str = include_str!("fixtures/diagnostics/unseparated-adjacent-statements.verse");

fn cli(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .args(args)
        .output()
        .expect("launch verse-fmt")
}

fn cli_in(root: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(args)
        .output()
        .expect("launch verse-fmt")
}

#[test]
fn help_succeeds_without_reading_input() {
    let out = cli(&["--help"]);
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    for flag in ["--write", "--check", "--diff", "--stdin-filepath"] {
        assert!(help.contains(flag), "missing {flag}");
    }
}

#[test]
fn version_is_the_package_version() {
    let out = cli(&["--version"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        concat!("verse-fmt ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_flags_fail_without_source_output() {
    for args in [
        vec!["--unknown"],
        vec![".", "--write", "--check"],
        vec![".", "--check", "--diff"],
        vec!["-", "--write"],
        vec![],
    ] {
        let out = cli(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[test]
fn nonexistent_file_is_not_success() {
    let out = cli(&["does-not-exist.verse"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}

/// The whole `Cli::validate` rejection matrix, one invocation shape per row:
/// exit 2, the rule on stderr, nothing on stdout and no `[stage=…]` marker,
/// because an invocation is rejected before any stage is known (docs/cli.md).
/// Every row is decided from argv alone, so the run happens in a tree holding
/// sources that need formatting: a row that started reading or walking would
/// answer with a report or a missing-path failure instead of the rule below.
#[test]
fn every_invocation_rejection_exits_two_with_its_rule_on_stderr() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("a.verse"), b"A:=1\n").unwrap();
    std::fs::write(root.join("b.verse"), b"B:=2\n").unwrap();
    std::fs::create_dir(root.join("sources")).unwrap();

    for (args, rule) in [
        (
            vec!["-", "a.verse"],
            "stdin '-' cannot be combined with other paths",
        ),
        (vec!["-", "--write"], "--write cannot be used with stdin"),
        (
            vec!["a.verse", "--stdin-filepath", "virtual.verse"],
            "--stdin-filepath requires stdin '-'",
        ),
        (
            vec!["a.verse", "--diff", "--output-format", "json"],
            "--output-format json cannot be combined with --diff",
        ),
        (
            vec!["--show-config", "--output-format", "json"],
            "--output-format json cannot be combined with --show-config",
        ),
        (
            vec!["a.verse", "--explain", "--output-format", "json"],
            "--explain is text only and cannot be combined with --output-format json",
        ),
        (
            vec!["--show-config", "--explain"],
            "--explain cannot be combined with --show-config; --show-config prints TOML and --explain describes refusals, so only one may be used",
        ),
        (
            vec![],
            "no input; use verse-fmt <file>, or verse-fmt . --check (see --help)",
        ),
        (
            vec!["sources"],
            "directories and multiple files require --write, --check, or --diff",
        ),
        (
            vec!["a.verse", "b.verse"],
            "directories and multiple files require --write, --check, or --diff",
        ),
    ] {
        let out = cli_in(root, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(rule), "{args:?}: {error}");
        assert!(!error.contains("[stage="), "{args:?}: {error}");
    }
}

/// docs/cli.md: "`--stdin-filepath` is a virtual path for config/labels only."
/// `--show-config` is the documented exception to the rule that
/// `--stdin-filepath` requires stdin '-', so the pair stays a valid invocation,
/// prints the resolved configuration and never creates the virtual path.
#[test]
fn show_config_keeps_stdin_filepath_as_the_documented_exception() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let out = cli_in(
        root,
        &["--show-config", "--stdin-filepath", "sub/virtual.verse"],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let shown = String::from_utf8(out.stdout).unwrap();
    assert!(shown.contains("schema-version"), "{shown}");
    assert!(!root.join("sub").exists());
}

/// Exit 1 means a change is pending and exit 0 means the tree is clean. In text
/// mode `--check` names the pending files on stdout, so a CI author can pipe the
/// list straight into another tool, and reports the scope it covered on stderr,
/// so a clean run is not indistinguishable from a run that checked nothing
/// (docs/cli.md).
#[test]
fn check_names_pending_files_on_stdout_and_exits_one() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();
    std::fs::write(root.join("clean.verse"), b"B := 2\n").unwrap();

    let out = cli_in(root, &[".", "--check"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(out.stdout, b"dirty.verse\n", "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 2 file(s), changed 1"
    );

    let out = cli_in(root, &["clean.verse", "--check"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 1 file(s), changed 0"
    );
}

/// `--diff` shares the check exit codes, puts the unified diff on stdout and
/// leaves every byte on disk alone; a clean tree exits 0 with empty stdout. Its
/// summary says `would change`, because a diff applies nothing.
#[test]
fn diff_prints_a_pending_change_without_writing_and_exits_one() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();

    let out = cli_in(root, &[".", "--diff"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 1 file(s), would change 1"
    );
    let diff = String::from_utf8(out.stdout).unwrap();
    assert!(diff.contains("--- a/dirty.verse"), "{diff}");
    assert!(diff.contains("+++ b/dirty.verse"), "{diff}");
    assert!(diff.contains("-A:=1\n"), "{diff}");
    assert!(diff.contains("+A := 1\n"), "{diff}");
    assert_eq!(std::fs::read(root.join("dirty.verse")).unwrap(), b"A:=1\n");

    let clean = tempfile::tempdir().unwrap();
    std::fs::write(clean.path().join("clean.verse"), b"A := 1\n").unwrap();
    let out = cli_in(clean.path(), &[".", "--diff"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 1 file(s), would change 0"
    );
}

/// The summary is a stderr line, never part of either report: `--check` stdout
/// stays the changed-file list and `--diff` stdout stays the diff, so a redirect
/// of stdout is still machine-usable. `--verbose` exclusion reasons keep
/// preceding it on stderr.
#[test]
fn the_read_only_summary_stays_out_of_stdout() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();

    let out = cli_in(root, &[".", "--check", "--verbose"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(out.stdout, b"dirty.verse\n", "{out:?}");
    let log = String::from_utf8(out.stderr).unwrap();
    assert_eq!(
        log.trim().lines().last().unwrap(),
        "checked 1 file(s), changed 1"
    );

    let out = cli_in(root, &[".", "--diff"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let diff = String::from_utf8(out.stdout).unwrap();
    assert!(!diff.contains("checked "), "{diff}");
    assert!(diff.ends_with("+A := 1\n"), "{diff}");
}

/// `--output-format json` keeps stdout to exactly one envelope, which reports the
/// same counts in `summary`; the text summary belongs to text mode alone
/// (docs/cli.md, docs/report-contract.md).
#[test]
fn json_reports_the_counts_in_the_envelope_and_prints_no_summary() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();
    std::fs::write(root.join("clean.verse"), b"B := 2\n").unwrap();

    let out = cli_in(root, &[".", "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(!stdout.contains("checked "), "{stdout}");
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(report.is_object(), "{stdout}");
    assert_eq!(report["summary"]["filesChecked"], 2, "{stdout}");
    assert_eq!(report["summary"]["filesChanged"], 1, "{stdout}");
}

/// A refusal means the scope never completed, so the run exits 2 with its own
/// diagnostic and no summary line in either read-only mode (docs/cli.md).
#[test]
fn a_refused_source_exits_two_without_a_summary() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();
    std::fs::write(root.join("broken.verse"), b"<# unterminated\n").unwrap();

    for mode in ["--check", "--diff"] {
        let out = cli_in(root, &[".", mode]);
        assert_eq!(out.status.code(), Some(2), "{mode}: {out:?}");
        assert!(out.stdout.is_empty(), "{mode}: {out:?}");
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains("unterminated block comment"), "{error}");
        assert!(!error.contains("checked "), "{mode}: {error}");
    }
}

/// A refusal is not a completed scope count, so no read-only mode prints the
/// summary line, whichever stage refused. The adjacent-structure guard is the
/// refusal a formatter user actually meets on real source: text `--check` and
/// text `--diff` exit 2 with the diagnostic alone on stderr, and `--output-format
/// json` keeps stdout to exactly one envelope whose `summary` carries the counts
/// and reports the run incomplete (docs/cli.md, docs/report-contract.md).
#[test]
fn a_refused_guard_source_prints_no_summary_in_any_read_only_mode() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("guard.verse"), ADJACENT).unwrap();
    // A clean sibling shows the refusal is what suppresses the line: the scope
    // did cover two files, so a summary would have had something to count.
    std::fs::write(root.join("clean.verse"), b"B := 2\n").unwrap();

    for mode in ["--check", "--diff"] {
        let out = cli_in(root, &[".", mode]);
        assert_eq!(out.status.code(), Some(2), "{mode}: {out:?}");
        assert!(out.stdout.is_empty(), "{mode}: {out:?}");
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(
            error.contains("ambiguous adjacent top-level statements"),
            "{mode}: {error}"
        );
        assert!(error.contains("[stage=parser]"), "{mode}: {error}");
        assert!(error.contains("[class=guard]"), "{mode}: {error}");
        // The summary line is the only thing this run must not print, and it
        // always starts with `checked `.
        assert!(!error.contains("checked "), "{mode}: {error}");
        // The refusal is the whole log: one line, so the absence above cannot
        // pass on an empty or truncated stderr.
        assert_eq!(error.lines().count(), 1, "{mode}: {error}");
    }

    let out = cli_in(root, &[".", "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    // One envelope and nothing after it: a trailing summary line would make this
    // parse fail, so a single `from_str` pins the whole of stdout.
    let stdout = String::from_utf8(out.stdout).unwrap();
    let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(report.is_object(), "{stdout}");
    assert!(!stdout.contains("checked "), "{stdout}");
    assert_eq!(report["summary"]["filesChecked"], 2, "{stdout}");
    assert_eq!(report["summary"]["filesChanged"], 0, "{stdout}");
    assert_eq!(report["summary"]["filesUnchanged"], 1, "{stdout}");
    assert_eq!(report["summary"]["filesRefused"], 1, "{stdout}");
    assert_eq!(report["summary"]["complete"], false, "{stdout}");
    let refused = report["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "guard.verse")
        .unwrap();
    assert_eq!(refused["status"], "refused", "{stdout}");
    assert_eq!(refused["reason"]["stage"], "parser", "{stdout}");
    assert_eq!(refused["reason"]["class"], "guard", "{stdout}");
    // The refusal still reaches stderr in machine mode, and it is still not a
    // summary.
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        error.contains("ambiguous adjacent top-level statements"),
        "{error}"
    );
    assert!(!error.contains("checked "), "{error}");
}

/// The `--write` summary belongs to stderr alone, so stdout stays free for a
/// redirect. A clean tree is the portable shape: `src/write.rs` commits a
/// replacement only on Windows, so a non-zero changed count is pinned there.
#[test]
fn write_reports_its_summary_on_stderr_and_never_on_stdout() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("clean.verse"), b"A := 1\n").unwrap();

    let out = cli_in(root, &[".", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 1 file(s), changed 0"
    );
}

#[cfg(windows)]
#[test]
fn write_counts_the_files_it_changed_on_stderr() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("dirty.verse"), b"A:=1\n").unwrap();
    std::fs::write(root.join("clean.verse"), b"B := 2\n").unwrap();

    let out = cli_in(root, &[".", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().trim(),
        "checked 2 file(s), changed 1"
    );
    assert_eq!(
        std::fs::read(root.join("dirty.verse")).unwrap(),
        b"A := 1\n"
    );
}
