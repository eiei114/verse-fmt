//! `--output-format json` contract: envelope shape, status mapping, schema
//! validity, determinism and the text-path compatibility promise.
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn schema() -> serde_json::Value {
    serde_json::from_str(include_str!("../docs/diagnostics.schema.json")).unwrap()
}

/// Minimal draft-07 subset validator: the schema uses only `type`, `required`,
/// `properties`, `additionalProperties`, `enum`, `const`, `items`, `minimum`,
/// `minLength`, `$ref`, `if`/`then`/`else` and `not`. Keeping the check in-tree
/// means the schema is enforced on every `cargo test` without another service.
fn validate(
    value: &serde_json::Value,
    schema: &serde_json::Value,
    root: &serde_json::Value,
) -> Vec<String> {
    let schema = match schema.get("$ref").and_then(|r| r.as_str()) {
        Some(reference) => {
            let pointer = reference.trim_start_matches("#/");
            pointer
                .split('/')
                .fold(root, |node, key| &node[key])
                .clone()
        }
        None => schema.clone(),
    };
    let mut errors = Vec::new();
    if let Some(expected) = schema.get("const")
        && value != expected
    {
        errors.push(format!("expected const {expected}, got {value}"));
    }
    if let Some(values) = schema.get("enum").and_then(|e| e.as_array())
        && !values.contains(value)
    {
        errors.push(format!("{value} is not one of {values:?}"));
    }
    if let Some(kind) = schema.get("type") {
        let kinds: Vec<&str> = match kind {
            serde_json::Value::String(s) => vec![s.as_str()],
            other => other
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                .collect(),
        };
        let matches = kinds.iter().any(|kind| match *kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.is_i64() || value.is_u64(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            other => panic!("unsupported schema type {other}"),
        });
        if !matches {
            errors.push(format!("{value} is not of type {kinds:?}"));
            return errors;
        }
    }
    if let Some(minimum) = schema.get("minimum").and_then(|m| m.as_i64())
        && value.as_i64().is_some_and(|n| n < minimum)
    {
        errors.push(format!("{value} is below the minimum {minimum}"));
    }
    if let Some(minimum) = schema.get("minLength").and_then(|m| m.as_u64())
        && value
            .as_str()
            .is_some_and(|s| s.chars().count() < minimum as usize)
    {
        errors.push(format!("{value} is shorter than {minimum}"));
    }
    if let Some(items) = schema.get("items")
        && let Some(array) = value.as_array()
    {
        for item in array {
            errors.extend(validate(item, items, root));
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(|r| r.as_array()) {
            for key in required {
                let key = key.as_str().unwrap();
                if !object.contains_key(key) {
                    errors.push(format!("missing required property {key:?}"));
                }
            }
        }
        if let Some(properties) = schema.get("properties").and_then(|p| p.as_object()) {
            for (key, child) in object {
                match properties.get(key) {
                    Some(property) => errors.extend(validate(child, property, root)),
                    None if schema.get("additionalProperties")
                        == Some(&serde_json::Value::Bool(false)) =>
                    {
                        errors.push(format!("unexpected property {key:?}"));
                    }
                    None => (),
                }
            }
        }
        if let (Some(condition), Some(then), Some(otherwise)) =
            (schema.get("if"), schema.get("then"), schema.get("else"))
        {
            let branch = if validate(value, condition, root).is_empty() {
                then
            } else {
                otherwise
            };
            errors.extend(validate(value, branch, root));
        }
        if let Some(branch) = schema.get("not")
            && validate(value, branch, root).is_empty()
        {
            errors.push("value matches a forbidden shape".into());
        }
    }
    errors
}

fn assert_valid(envelope: &str) {
    let schema = schema();
    let value: serde_json::Value = serde_json::from_str(envelope).unwrap();
    let errors = validate(&value, &schema, &schema);
    assert!(
        errors.is_empty(),
        "schema violations: {errors:?}\n{envelope}"
    );
}

fn run(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

fn pipe(root: &Path, args: &[&str], input: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn envelope(out: &std::process::Output) -> serde_json::Value {
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    assert_valid(&text);
    serde_json::from_str(&text).unwrap()
}

#[test]
fn reports_unchanged_would_format_formatted_and_refused() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "ok.verse", "A := 1\n");
    put(root, "needs.verse", "B:=2\n");
    put(root, "broken.verse", "<# unterminated\n");

    let out = run(root, &[".", "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let report = envelope(&out);
    assert_eq!(report["schemaVersion"], 1);
    assert_eq!(report["tool"]["name"], "verse-fmt");
    assert_eq!(report["tool"]["version"], env!("CARGO_PKG_VERSION"));
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 3, "{report}");
    let status = |path: &str| {
        files.iter().find(|file| file["path"] == path).unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(status("ok.verse"), "unchanged");
    assert_eq!(status("needs.verse"), "would-format");
    assert_eq!(status("broken.verse"), "refused");
    assert_eq!(report["summary"]["filesChecked"], 3);
    assert_eq!(report["summary"]["filesChanged"], 1);
    assert_eq!(report["summary"]["filesUnchanged"], 1);
    assert_eq!(report["summary"]["filesRefused"], 1);
    assert_eq!(report["summary"]["complete"], false);
    assert_eq!(report["executionErrors"].as_array().unwrap().len(), 1);
    assert_eq!(report["executionErrors"][0]["path"], "broken.verse");

    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");

    fs::remove_file(root.join("broken.verse")).unwrap();
    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report = envelope(&out);
    assert_eq!(report["files"][0]["path"], "needs.verse");
    assert_eq!(report["files"][0]["status"], "formatted");
    assert_eq!(report["files"][1]["path"], "ok.verse");
    assert_eq!(report["files"][1]["status"], "unchanged");
    assert_eq!(report["summary"]["complete"], true);
    assert!(report["files"][1].get("reason").is_none(), "{report}");
}

#[test]
fn machine_output_is_deterministic_and_carries_no_human_text() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "nested 日本語/device.verse", "A:=1\n");
    let first = run(root, &[".", "--check", "--output-format", "json"]);
    let second = run(
        root,
        &[
            "--color",
            "always",
            ".",
            "--check",
            "--output-format",
            "json",
        ],
    );
    assert_eq!(first.stdout, second.stdout);
    let text = String::from_utf8(first.stdout).unwrap();
    assert!(!text.contains('\u{1b}'), "{text}");
    assert!(!text.contains(root.to_str().unwrap()), "{text}");
    assert!(!text.contains('\\'), "{text}");
    assert_eq!(first.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["files"][0]["path"], "nested 日本語/device.verse");
    assert_eq!(report["files"][0]["reason"]["stage"], "layout");
}

#[test]
fn always_overrides_no_color_while_machine_output_stays_esc_free() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    let run_with = |no_color: Option<&str>, args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_verse-fmt"));
        command.current_dir(root).args(args);
        match no_color {
            Some(value) => {
                command.env("NO_COLOR", value);
            }
            None => {
                command.env_remove("NO_COLOR");
            }
        }
        command.output().unwrap()
    };

    // The documented precedence: `always` emits ANSI even with NO_COLOR set.
    let out = run_with(Some("1"), &[".", "--diff", "--color", "always"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.contains(&b'\x1b'), "{out:?}");

    // Machine output never carries ANSI, with NO_COLOR set or unset.
    for no_color in [None, Some("1")] {
        let out = run_with(
            no_color,
            &[
                ".",
                "--check",
                "--color",
                "always",
                "--output-format",
                "json",
            ],
        );
        assert_eq!(out.status.code(), Some(1), "{no_color:?}: {out:?}");
        envelope(&out);
        assert!(!out.stdout.contains(&b'\x1b'), "{no_color:?}: {out:?}");
        assert!(!out.stderr.contains(&b'\x1b'), "{no_color:?}: {out:?}");
    }
}

#[test]
fn conflicting_combinations_fail_without_emitting_json() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    for args in [
        vec![".", "--diff", "--output-format", "json"],
        vec!["--show-config", "--output-format", "json"],
    ] {
        let out = run(root, &args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("cannot be combined"),
            "{args:?}"
        );
    }
}

#[test]
fn text_format_stays_the_default_and_matches_the_explicit_flag() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    for args in [
        vec![".", "--check"],
        vec!["."],
        vec!["a.verse"],
        vec![".", "--diff"],
        vec!["--show-config"],
        vec![".", "--check", "--verbose"],
        vec!["missing.verse"],
    ] {
        let bare = run(root, &args);
        let mut explicit = vec!["--output-format", "text"];
        explicit.extend(args.iter().copied());
        let flagged = run(root, &explicit);
        assert_eq!(bare.stdout, flagged.stdout, "{args:?}");
        assert_eq!(bare.stderr, flagged.stderr, "{args:?}");
        assert_eq!(bare.status.code(), flagged.status.code(), "{args:?}");
    }
}

#[test]
fn refusals_map_to_the_stage_that_actually_decided() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    // Every stage the binary can honestly attribute today. `validation` is a
    // defensive internal guard that no known input reaches; `discovery`,
    // `write` and `reporting` are reserved by the shared contract.
    let cases = [
        ("lexer.verse", "<# unterminated\n", "lexer"),
        ("delimiter.verse", "A := (1\n", "lexer"),
        ("parser.verse", "Text:=<p>Hello</p>\n", "parser"),
        ("structure.verse", "A()\n  B()\n", "structure"),
        ("source.verse", "A:=1\0\n", "source"),
        ("tab.verse", "f():void =\n\tA()\n", "structure"),
    ];
    for (file, text, expected) in cases {
        put(root, file, text);
        let out = run(root, &[file, "--check", "--output-format", "json"]);
        assert_eq!(out.status.code(), Some(2), "{file}: {out:?}");
        let report = envelope(&out);
        assert_eq!(
            report["files"][0]["reason"]["stage"], expected,
            "{file}: {report}"
        );
        assert!(
            report["files"][0]["reason"]["offset"].is_number(),
            "{file}: {report}"
        );
        assert_eq!(report["files"][0]["status"], "refused");
        fs::remove_file(root.join(file)).unwrap();
    }
}

#[test]
fn the_envelope_validates_when_a_guard_refusal_carries_an_underlying_parse_error() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    // Self-authored: two unseparated statements on one line (what the guard
    // refuses) plus markup the base grammar rejects (the raw ERROR underneath).
    put(
        root,
        "guard.verse",
        "First := 1 Second := 2\nBanner:=<p>Plain text</p>\n",
    );
    let out = run(root, &[".", "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    // `envelope` validates the bytes against docs/diagnostics.schema.json.
    let report = envelope(&out);
    let reason = &report["files"][0]["reason"];
    assert_eq!(reason["stage"], "parser", "{report}");
    assert_eq!(reason["class"], "guard", "{report}");
    assert_eq!(reason["underlying"][0]["class"], "parse", "{report}");
    assert_eq!(reason["underlying"][0]["nodeKind"], "ERROR", "{report}");
}

#[test]
fn discovery_failures_still_emit_an_envelope_with_null_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let out = run(root, &["missing.verse", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let report = envelope(&out);
    assert_eq!(report["files"].as_array().unwrap().len(), 0);
    assert_eq!(report["summary"]["complete"], false);
    assert_eq!(
        report["executionErrors"][0]["path"],
        serde_json::Value::Null
    );
    assert!(
        report["executionErrors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("missing.verse")
    );
}

/// `(path relative to root, bytes)` for every entry under `root`, directories
/// included (as an empty byte vector) so a run that creates a directory is
/// visible too, so a run that must create nothing can be compared against the
/// directory it started from.
fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut entries = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if path.is_dir() {
                pending.push(path);
                entries.push((relative, Vec::new()));
            } else {
                entries.push((relative, fs::read(&path).unwrap()));
            }
        }
    }
    entries.sort();
    entries
}

/// Zero eligible sources is one execution error with `path: null`, never a
/// refusal and never an empty success: the envelope keeps the shape a discovery
/// failure has, so a CI author can tell "this directory holds no Verse files"
/// from "the tool refused my source" without parsing stderr. `--write` on the
/// same directory creates nothing, and the text path keeps its wording with the
/// one stage the code actually attributes.
#[test]
fn a_directory_with_no_eligible_source_reports_one_null_path_error_and_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();

    let out = run(root, &[".", "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    // `envelope` validates the bytes against docs/diagnostics.schema.json.
    let report = envelope(&out);
    assert_eq!(report["files"].as_array().unwrap().len(), 0, "{report}");
    assert_eq!(report["summary"]["filesChecked"], 0, "{report}");
    assert_eq!(report["summary"]["filesChanged"], 0, "{report}");
    assert_eq!(report["summary"]["filesUnchanged"], 0, "{report}");
    assert_eq!(report["summary"]["filesRefused"], 0, "{report}");
    assert_eq!(report["summary"]["complete"], false, "{report}");
    let errors = report["executionErrors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{report}");
    assert_eq!(errors[0]["path"], serde_json::Value::Null, "{report}");
    assert!(
        errors[0]["message"]
            .as_str()
            .unwrap()
            .contains("no eligible .verse files found"),
        "{report}"
    );

    // The same directory under `--write`: still one execution error, and the
    // directory is byte-for-byte what it was before the run.
    let before = snapshot(root);
    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let report = envelope(&out);
    assert_eq!(report["files"].as_array().unwrap().len(), 0, "{report}");
    assert_eq!(report["summary"]["filesChecked"], 0, "{report}");
    assert_eq!(report["summary"]["complete"], false, "{report}");
    let errors = report["executionErrors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{report}");
    assert_eq!(errors[0]["path"], serde_json::Value::Null, "{report}");
    assert!(
        errors[0]["message"]
            .as_str()
            .unwrap()
            .contains("no eligible .verse files found"),
        "{report}"
    );
    assert_eq!(
        snapshot(root),
        before,
        "a run with no eligible source created or replaced something"
    );

    // Text mode keeps its promise: exit 2, the same message on stderr, nothing
    // on stdout, and only the stage the discovery path attributes.
    let text = run(root, &[".", "--check"]);
    assert_eq!(text.status.code(), Some(2), "{text:?}");
    assert!(text.stdout.is_empty(), "{text:?}");
    let stderr = String::from_utf8_lossy(&text.stderr).into_owned();
    assert!(
        stderr.contains("no eligible .verse files found"),
        "{stderr}"
    );
    assert!(stderr.contains("[stage=discovery]"), "{stderr}");
    for stage in [
        "source",
        "lexer",
        "parser",
        "structure",
        "layout",
        "validation",
        "write",
        "reporting",
    ] {
        assert!(!stderr.contains(&format!("[stage={stage}]")), "{stderr}");
    }
}

/// A machine message must carry no absolute spelling at all. Asserting on the
/// absence of a drive prefix and of backslashes is spelling-independent: a temp
/// directory can be reported verbatim (`\\?\…`) or short-named (`RUNNER~1`),
/// and neither form is allowed here.
fn assert_relative(message: &str, context: &impl std::fmt::Display) {
    assert!(!message.contains('\\'), "{context}");
    assert!(
        !message.contains(":\\") && !message.contains(":/"),
        "absolute path leaked into the machine report: {context}"
    );
    assert!(!message.starts_with('/'), "{context}");
}

/// A write failure is an execution error for one path, never a `refused` file:
/// a refusal means the source was analyzed and rejected. Files staged but never
/// committed must also not claim `formatted`, because no byte reached them.
#[cfg(windows)]
#[test]
fn a_write_failure_is_an_execution_error_and_leaves_staged_files_unwritten() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    put(root, "z.verse", "Z:=2\n");
    let original = fs::metadata(root.join("z.verse")).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(root.join("z.verse"), readonly).unwrap();

    let out = run(root, &[".", "--write"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(stderr.contains("read-only file"), "{stderr}");
    // The text path is untouched: it still prints a native, absolute spelling,
    // so it keeps backslashes the machine copy is required to normalize. The
    // exact spelling is not asserted — a temp directory can be reported
    // verbatim (`\\?\…`) or short-named (`RUNNER~1`) depending on the host.
    assert!(stderr.contains('\\'), "{stderr}");
    // The write-stage marker is part of the text contract: exactly once, on
    // the first line so a multi-line batch report stays greppable, and never
    // a marker for a stage that did not decide this failure.
    assert_eq!(stderr.matches("[stage=write]").count(), 1, "{stderr}");
    assert!(
        stderr.lines().next().unwrap().contains("[stage=write]"),
        "{stderr}"
    );
    assert!(!stderr.contains("[stage=discovery]"), "{stderr}");
    assert!(!stderr.contains("[stage=reporting]"), "{stderr}");
    assert_eq!(fs::read(root.join("a.verse")).unwrap(), b"A:=1\n");
    assert_eq!(fs::read(root.join("z.verse")).unwrap(), b"Z:=2\n");

    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let report = envelope(&out);

    let status = |path: &str| {
        report["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["path"] == path)
            .unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // Preflight refused the whole batch, so nothing was replaced anywhere.
    assert_eq!(status("a.verse"), "would-format", "{report}");
    assert_eq!(status("z.verse"), "would-format", "{report}");
    assert_eq!(report["summary"]["filesChanged"], 2, "{report}");
    assert_eq!(report["summary"]["filesRefused"], 0, "{report}");
    assert_eq!(report["summary"]["complete"], false, "{report}");
    assert_eq!(
        report["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|file| file["status"] == "refused")
            .count(),
        0,
        "a write failure must never fabricate a refusal: {report}"
    );
    let errors = report["executionErrors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{report}");
    assert_eq!(errors[0]["path"], "z.verse", "{report}");
    let message = errors[0]["message"].as_str().unwrap();
    assert!(message.contains("read-only file"), "{report}");
    assert_relative(message, &report);
    // Stage and class markers are text-only; the machine copy of the same
    // diagnostic keeps its documented marker-free shape.
    assert!(!message.contains("[stage="), "{report}");
    assert!(!message.contains("[class="), "{report}");

    // No write is attempted under `--check`, so no write-stage marker may
    // appear. Both sources analyze cleanly (would-format, not refused), so
    // this run carries no stage marker at all.
    let check = run(root, &[".", "--check"]);
    assert_eq!(check.status.code(), Some(1), "{check:?}");
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(!output.contains("[stage="), "{output}");
}

/// Diagnostics built from absolute paths keep their host spelling on stderr and
/// reach the envelope as root-relative labels: the contract forbids absolute
/// paths in machine output.
#[test]
fn machine_messages_carry_no_absolute_paths_while_stderr_keeps_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A := 1\n");
    let absolute = root.join("missing folder").join("gone.verse");
    let absolute = absolute.to_str().unwrap();

    let out = run(root, &[absolute, "--check", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let report = envelope(&out);
    let message = report["executionErrors"][0]["message"].as_str().unwrap();
    assert_relative(message, &report);
    assert!(
        message.contains("missing folder/gone.verse"),
        "the affected source is still identifiable: {report}"
    );

    let text = run(root, &[absolute, "--check"]);
    assert_eq!(text.status.code(), Some(2), "{text:?}");
    let stderr = String::from_utf8_lossy(&text.stderr).into_owned();
    assert!(stderr.contains("gone.verse"), "{stderr}");
    // Native spelling, untouched: the text path keeps the host separators the
    // machine copy is required to normalize.
    assert!(stderr.contains('\\'), "{stderr}");
}

/// `files[].path` is held to the same rule as messages: an absolute
/// `--stdin-filepath` reaches the envelope root-relative (or masked when the
/// host spelling differs from the canonical root), while the text path keeps
/// printing the label exactly as given.
#[test]
fn an_absolute_stdin_filepath_is_not_reported_as_an_absolute_path() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let virtual_path = root.join("sub").join("s.verse");
    let virtual_path = virtual_path.to_str().unwrap();
    let out = pipe(
        root,
        &[
            "-",
            "--stdin-filepath",
            virtual_path,
            "--check",
            "--output-format",
            "json",
        ],
        b"A:=1\n",
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = envelope(&out);
    let path = report["files"][0]["path"].as_str().unwrap();
    assert_relative(path, &report);
    assert!(path.ends_with("sub/s.verse"), "{report}");
    assert_eq!(report["files"][0]["status"], "would-format", "{report}");

    let text = pipe(
        root,
        &["-", "--stdin-filepath", virtual_path, "--check"],
        b"A:=1\n",
    );
    assert_eq!(text.status.code(), Some(1), "{text:?}");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        format!("{}\n", virtual_path.replace('\\', "/"))
    );
}

#[test]
fn invalid_utf8_on_stdin_is_reported_as_a_source_refusal() {
    let temp = tempfile::tempdir().unwrap();
    let out = pipe(
        temp.path(),
        &["-", "--check", "--output-format", "json"],
        b"A := 1\n\xff",
    );

    assert_eq!(out.status.code(), Some(2), "{out:?}");
    // `envelope` parses all stdout as a single JSON value and validates it.
    let report = envelope(&out);
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{report}");
    assert_eq!(files[0]["path"], "<stdin>", "{report}");
    assert_eq!(files[0]["status"], "refused", "{report}");
    assert_eq!(files[0]["reason"]["stage"], "source", "{report}");
}

/// A successful `--write` still reports `formatted` for exactly the files that
/// were replaced, and `--write` without a failure is unchanged.
#[test]
fn a_successful_write_promotes_only_replaced_files_to_formatted() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    put(root, "b.verse", "B := 2\n");
    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report = envelope(&out);
    assert_eq!(report["files"][0]["path"], "a.verse");
    assert_eq!(report["files"][0]["status"], "formatted");
    assert_eq!(report["files"][0]["reason"]["stage"], "layout");
    assert_eq!(report["files"][1]["status"], "unchanged");
    assert_eq!(report["summary"]["filesChanged"], 1);
    assert_eq!(report["summary"]["filesRefused"], 0);
    assert_eq!(report["summary"]["complete"], true);
    assert_eq!(report["executionErrors"].as_array().unwrap().len(), 0);
    assert_eq!(fs::read(root.join("a.verse")).unwrap(), b"A := 1\n");
    assert_eq!(fs::read(root.join("b.verse")).unwrap(), b"B := 2\n");
}

/// The `--write` scope summary is a text-mode line only. A caller that asked for
/// the envelope already holds `summary.filesChecked` and `summary.filesChanged`,
/// so printing the same counts on stderr as well makes a merged `2>&1` log count
/// the writes twice. Text mode keeps exactly the one line it always printed.
#[test]
fn a_json_write_prints_no_scope_summary_on_stderr() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    put(root, "b.verse", "B := 2\n");

    let out = run(root, &[".", "--write", "--output-format", "json"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let stderr = String::from_utf8(out.stderr.clone()).unwrap();
    assert!(!stderr.contains("checked "), "{stderr}");
    assert_eq!(stderr, "", "a clean json write must keep stderr empty");
    let report = envelope(&out);
    assert_eq!(report["summary"]["filesChecked"], 2, "{report}");
    assert_eq!(report["summary"]["filesChanged"], 1, "{report}");
    assert_eq!(report["summary"]["complete"], true, "{report}");

    // Text mode: the same work still reports its scope, once, on stderr.
    fs::write(root.join("a.verse"), "A:=3\n").unwrap();
    let out = run(root, &[".", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let stderr = String::from_utf8(out.stderr.clone()).unwrap();
    assert_eq!(stderr, "checked 2 file(s), changed 1\n", "{stderr}");
    assert!(out.stdout.is_empty(), "{out:?}");
}
