use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn discovers_sorted_unique_sources_with_explanations() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "b.verse", "B:=2\n");
    put(root, "a.VERSE", "A:=1\n");
    put(root, ".hidden.verse", "invalid!");
    put(root, "Generated.digest.verse", "invalid!");
    put(root, "Saved/auto.verse", "invalid!");
    put(root, "Intermediate/auto.verse", "invalid!");
    put(root, "Vendor/auto.verse", "invalid!");
    put(root, "ignored.verse", "invalid!");
    put(root, ".gitignore", "ignored.verse\n");
    put(
        root,
        "verse.toml",
        "[files]\nexclude = ['Vendor/**']\n[lint]\nfuture-rule = true\n",
    );
    let out = run(root, &[".", "b.verse", "--check", "--verbose"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace('\r', ""),
        "a.VERSE\nb.verse\n"
    );
    let log = String::from_utf8(out.stderr).unwrap();
    for reason in [
        ".gitignore",
        "hidden",
        "protection",
        "verse.toml exclude",
        "2 eligible",
    ] {
        assert!(log.contains(reason), "{log}");
    }
}

/// docs/cli.md: "Files are identity-deduplicated and sorted by relative
/// forward-slash labels." A repeated or differently-spelled sibling input is
/// one file, not two results; a same-named file in another directory is a
/// genuinely distinct source and keeps its own entry.
#[test]
fn repeated_sibling_inputs_are_identity_deduplicated() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    put(root, "sub/a.verse", "A:=1\n");

    for inputs in [["a.verse", "a.verse"], ["a.verse", "./a.verse"]] {
        let out = run(
            root,
            &[inputs[0], inputs[1], "--check", "--output-format", "json"],
        );
        assert_eq!(out.status.code(), Some(1), "{inputs:?}: {out:?}");
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let files = report["files"].as_array().unwrap();
        assert_eq!(files.len(), 1, "{inputs:?}: {report}");
        assert_eq!(files[0]["path"], "a.verse", "{inputs:?}: {report}");
        assert_eq!(files[0]["status"], "would-format", "{inputs:?}: {report}");
        assert_eq!(report["summary"]["filesChecked"], 1, "{inputs:?}: {report}");
        assert_eq!(report["summary"]["filesChanged"], 1, "{inputs:?}: {report}");
        assert_eq!(
            report["executionErrors"].as_array().unwrap().len(),
            0,
            "{inputs:?}: {report}"
        );

        // The text path prints the label exactly once.
        let out = run(root, &[inputs[0], inputs[1], "--check"]);
        assert_eq!(out.status.code(), Some(1), "{inputs:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace('\r', ""),
            "a.verse\n",
            "{inputs:?}"
        );
    }

    // Identity dedupe never collapses distinct files that share a name.
    let out = run(
        root,
        &[
            "sub/a.verse",
            "a.verse",
            "--check",
            "--output-format",
            "json",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{report}");
    assert_eq!(files[0]["path"], "a.verse", "{report}");
    assert_eq!(files[1]["path"], "sub/a.verse", "{report}");
    assert_eq!(report["summary"]["filesChecked"], 2, "{report}");
}

/// Identity dedupe, not path-string dedupe: a hard-linked alias keeps its own
/// canonical path but shares one file identity, so keying the `src/files.rs`
/// guard on the label instead would report the same source twice.
#[test]
fn hard_linked_alias_inputs_report_one_entry() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    fs::hard_link(root.join("a.verse"), root.join("alias.verse")).unwrap();

    let out = run(
        root,
        &[
            "a.verse",
            "alias.verse",
            "--check",
            "--output-format",
            "json",
        ],
    );
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{report}");
    assert_eq!(files[0]["path"], "a.verse", "{report}");
    assert_eq!(report["summary"]["filesChecked"], 1, "{report}");
    assert_eq!(
        report["executionErrors"].as_array().unwrap().len(),
        0,
        "{report}"
    );
}

/// The write path shares discovery, so a repeated input is one write, not a
/// second `formatted` entry. Safe replacement is verified only on Windows
/// (see tests/write-cli.rs), so this runs where writes can succeed.
#[cfg(windows)]
#[test]
fn repeated_sibling_inputs_are_written_once() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");

    let out = run(
        root,
        &["a.verse", "a.verse", "--write", "--output-format", "json"],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 1, "{report}");
    assert_eq!(files[0]["path"], "a.verse", "{report}");
    assert_eq!(files[0]["status"], "formatted", "{report}");
    assert_eq!(report["summary"]["filesChecked"], 1, "{report}");
    assert_eq!(report["summary"]["filesChanged"], 1, "{report}");
    assert_eq!(
        report["executionErrors"].as_array().unwrap().len(),
        0,
        "{report}"
    );
    assert_eq!(fs::read(root.join("a.verse")).unwrap(), b"A := 1\n");
}

#[test]
fn project_beneath_generated_names_still_protects_its_own_generated_content() {
    let temp = tempfile::tempdir().unwrap();
    let mono = temp.path().join("Mono");
    fs::create_dir_all(mono.join(".git")).unwrap();
    let root = mono.join("Saved/Intermediate/Project");
    put(&root, "verse.toml", "schema-version = 1\n");
    put(&root, "src/ordinary.verse", "A:=1\n");
    let protected = [
        ("Saved", "Saved/nested/auto.verse"),
        ("Intermediate", "Intermediate/nested/auto.verse"),
        ("Metadata/.git", "Metadata/.git/nested/auto.verse"),
        ("Api.digest.verse", "Api.digest.verse"),
    ];
    for (_, file) in protected {
        put(&root, file, "A:=1\n");
    }

    let out = run(&root, &[".", "--check", "--verbose"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace('\r', ""),
        "src/ordinary.verse\n"
    );
    let log = String::from_utf8(out.stderr).unwrap();
    for (entry, file) in protected {
        assert!(
            log.contains(&format!(
                "{entry}: excluded (generated file/directory or Git metadata protection)"
            )),
            "{log}"
        );
        let out = run(&root, &[file, "--check"]);
        assert_eq!(out.status.code(), Some(2), "{file}: {out:?}");
        assert!(out.stdout.is_empty(), "{file}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!(
                "{file}: excluded (generated file/directory or Git metadata protection)"
            )),
            "{file}: {out:?}"
        );
    }

    for (cwd, file) in [
        (root.clone(), "src/ordinary.verse"),
        (root.join("src"), "ordinary.verse"),
    ] {
        let out = run(&cwd, &[file, "--check"]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(out.stdout, b"src/ordinary.verse\n");
    }
    assert_nested_generated_files_are_refused(&root);
}

#[test]
fn generated_files_are_refused_from_nested_cwd_without_config() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Saved/Intermediate/Project");
    fs::create_dir_all(root.join(".git")).unwrap();
    put(&root, "src/ordinary.verse", "A:=1\n");

    let out = run(&root.join("src"), &[".", "--check"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(out.stdout, b"ordinary.verse\n");

    assert_nested_generated_files_are_refused(&root);
}

#[test]
fn generated_files_are_refused_from_nested_cwd_without_any_project_marker() {
    let temp = tempfile::tempdir().unwrap();
    assert_nested_generated_files_are_refused(temp.path());
}

fn assert_nested_generated_files_are_refused(root: &Path) {
    for generated in ["Saved", "Intermediate"] {
        let cwd = root.join(generated).join("nested");
        let original = "A:=1\n";
        put(&cwd, "auto.verse", original);
        for mode in ["--check", "--write"] {
            let out = run(&cwd, &["auto.verse", mode]);
            assert_eq!(out.status.code(), Some(2), "{generated} {mode}: {out:?}");
            assert!(out.stdout.is_empty(), "{generated} {mode}: {out:?}");
            let log = String::from_utf8_lossy(&out.stderr);
            assert!(
                log.contains(
                    "auto.verse: excluded (generated file/directory or Git metadata protection)"
                ),
                "{generated} {mode}: {log}"
            );
            assert_eq!(
                fs::read(cwd.join("auto.verse")).unwrap(),
                original.as_bytes()
            );
        }
    }
}

#[test]
fn explicit_files_override_gitignore_but_not_protected_or_config_excludes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, ".gitignore", "a.verse\n");
    put(root, "a.verse", "A:=1\n");
    put(root, ".hidden.verse", "H:=2\n");
    put(root, "Api.digest.verse", "A:=1\n");
    assert_eq!(run(root, &["a.verse", "--check"]).status.code(), Some(1));
    assert_eq!(
        run(root, &[".hidden.verse", "--check"]).status.code(),
        Some(1)
    );
    assert_eq!(
        run(root, &["Api.digest.verse", "--check"]).status.code(),
        Some(2)
    );
    put(root, "verse.toml", "[files]\nexclude=['a.verse']\n");
    assert_eq!(run(root, &["a.verse", "--check"]).status.code(), Some(2));
}

#[test]
fn respects_nested_gitignore_and_negation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, ".gitignore", "*.verse\n!keep.verse\n");
    put(root, "keep.verse", "Keep:=1\n");
    put(root, "other.verse", "Bad!\n");
    put(root, "sub/.gitignore", "!local.verse\n");
    put(root, "sub/local.verse", "Local:=1\n");
    let out = run(root, &[".", "--check"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace('\r', ""),
        "keep.verse\nsub/local.verse\n"
    );
}

#[test]
fn config_is_one_per_invocation_and_stops_at_git_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "verse.toml", "[format]\nline-ending='crlf'\n");
    put(root, "sub/verse.toml", "[format]\nline-ending='lf'\n");
    put(root, "sub/a.verse", "A:=1\n");
    let out = run(root, &["sub/a.verse"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"A := 1\r\n");
    let out = run(&root.join("sub"), &["a.verse"]);
    assert_eq!(out.stdout, b"A := 1\n");
    fs::remove_file(root.join("sub/verse.toml")).unwrap();
    fs::create_dir(root.join("sub/.git")).unwrap();
    assert_eq!(run(&root.join("sub"), &["a.verse"]).stdout, b"A := 1\n");
    assert_eq!(
        run(&root.join("sub"), &["a.verse", "--config", "../verse.toml"]).stdout,
        b"A := 1\r\n"
    );
}

#[test]
fn show_config_validates_own_keys_but_tolerates_sibling_keys() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "verse.toml",
        "schema-version=1\n[lint]\nfuture='okay'\n",
    );
    let out = run(root, &["--show-config"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let config: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(config["format"]["line-ending"].as_str(), Some("preserve"));
    for text in [
        "schema-version=99",
        "unknown=1",
        "[format]\nunknown=1",
        "[files]\nunknown=1",
        "lint=1",
        "[format]\nline-ending='native'",
        "[files]\nexclude=['!foo']",
    ] {
        put(root, "verse.toml", text);
        let out = run(root, &["--show-config"]);
        assert_eq!(out.status.code(), Some(2), "{text}: {out:?}");
        assert!(out.stdout.is_empty());
    }
}

/// docs/cli.md: "the sibling `[lint]` table is tolerated without validating
/// its rule settings" and "The tolerated `[lint]` table is never echoed by
/// `--show-config`." Arbitrary linter keys must format normally, while the
/// effective-settings output carries only this tool's own settings.
#[test]
fn lint_table_is_tolerated_for_formatting_but_hidden_from_show_config() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "verse.toml",
        "schema-version = 1\n[format]\nline-ending = 'lf'\n\
         [lint]\nno-warn = [\"SomeRule\"]\nseverity = \"warn\"\n",
    );
    put(root, "a.verse", "A:=1\r\n");
    let out = run(root, &["a.verse"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"A := 1\n");

    let out = run(root, &["--show-config"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("# source: "), "{text}");
    assert!(text.contains("\n# root: "), "{text}");
    // Check the settings body, not the source/root comment paths.
    let body = text.lines().skip(2).collect::<Vec<_>>().join("\n");
    for absent in ["lint", "severity", "no-warn", "SomeRule"] {
        assert!(!body.contains(absent), "{text}");
    }
    assert!(body.contains("[files]"), "{text}");
    assert!(body.contains("[format]"), "{text}");
    let config: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(config["schema-version"].as_integer(), Some(1));
    assert_eq!(config["format"]["line-ending"].as_str(), Some("lf"));
}

/// The tolerance is scoped to `lint` alone: an unknown top-level key beside a
/// valid `[lint]` table still fails with the existing unknown-field message.
#[test]
fn unknown_top_level_key_beside_lint_table_still_fails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(
        root,
        "verse.toml",
        "unknown = 1\n[lint]\nno-warn = [\"SomeRule\"]\nseverity = \"warn\"\n",
    );
    put(root, "a.verse", "A:=1\n");
    for args in [&["--show-config"][..], &["a.verse"][..]] {
        let out = run(root, args);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains("configuration "), "{args:?}: {stderr}");
        assert!(
            stderr.contains("unknown field `unknown`"),
            "{args:?}: {stderr}"
        );
    }
}

#[test]
fn show_config_accepts_utf8_bom() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(
        root.join("verse.toml"),
        b"\xEF\xBB\xBF[format]\nline-ending = 'crlf'\n",
    )
    .unwrap();

    let out = run(root, &["--show-config"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let config: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(config["format"]["line-ending"].as_str(), Some("crlf"));
}

/// docs/cli.md: "For virtual stdin, start at the virtual file's parent."
/// `--show-config --stdin-filepath …` answers which configuration a stdin run
/// for that virtual file would use, without reading any source, and an
/// explicit `--config` still overrides the search.
#[test]
fn show_config_searches_from_the_virtual_stdin_filepath_parent() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "verse.toml", "[format]\nline-ending='crlf'\n");
    put(root, "sub/verse.toml", "[format]\nline-ending='lf'\n");

    let out = run(
        root,
        &["--show-config", "--stdin-filepath", "sub/virtual.verse"],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let sub_config = fs::canonicalize(root.join("sub/verse.toml")).unwrap();
    assert!(
        text.starts_with(&format!(
            "# source: {:?}\n# root: {:?}\n",
            sub_config.display().to_string(),
            sub_config.parent().unwrap()
        )),
        "{text}"
    );
    let config: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(config["format"]["line-ending"].as_str(), Some("lf"));
    assert!(!root.join("sub/virtual.verse").exists());

    // Without the virtual path the same invocation searches from the current
    // directory, so the two answers differ exactly as the virtual path says.
    let bare = run(root, &["--show-config"]);
    assert_eq!(bare.status.code(), Some(0), "{bare:?}");
    let bare_text = String::from_utf8(bare.stdout.clone()).unwrap();
    let root_config = fs::canonicalize(root.join("verse.toml")).unwrap();
    assert!(
        bare_text.starts_with(&format!(
            "# source: {:?}\n# root: {:?}\n",
            root_config.display().to_string(),
            root_config.parent().unwrap()
        )),
        "{bare_text}"
    );
    let config: toml::Value = toml::from_str(&bare_text).unwrap();
    assert_eq!(config["format"]["line-ending"].as_str(), Some("crlf"));
    assert_ne!(text, bare_text);

    // An explicit --config beats both the virtual path and the cwd search.
    let explicit = run(
        root,
        &[
            "--show-config",
            "--stdin-filepath",
            "sub/virtual.verse",
            "--config",
            "verse.toml",
        ],
    );
    assert_eq!(explicit.status.code(), Some(0), "{explicit:?}");
    assert_eq!(explicit.stdout, bare.stdout, "{explicit:?}");
}

/// `--show-config` only searches for a configuration: a virtual path whose
/// directories do not exist neither fails nor reads any file, and the search
/// still finds the configuration above it.
#[test]
fn show_config_accepts_a_nonexistent_virtual_stdin_filepath() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "verse.toml", "[format]\nline-ending='lf'\n");

    let out = run(
        root,
        &[
            "--show-config",
            "--stdin-filepath",
            "missing/dir/virtual.verse",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let text = String::from_utf8(out.stdout.clone()).unwrap();
    let config: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(config["format"]["line-ending"].as_str(), Some("lf"));
    assert_eq!(out.stdout, run(root, &["--show-config"]).stdout);
    assert!(!root.join("missing").exists());
}

#[test]
fn invalid_utf8_config_refuses_write_without_changing_source() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = root.join("a.verse");
    let original = b"A:=1\n";
    fs::write(&source, original).unwrap();
    let config = root.join("verse.toml");
    // A lossy decoder would leave valid TOML because the bad byte is in a comment.
    fs::write(&config, b"[format]\nline-ending = 'lf' # \xFF\n").unwrap();

    let out = run(root, &["a.verse", "--write"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("configuration must be UTF-8"), "{stderr}");
    assert_eq!(fs::read(&source).unwrap(), original);

    // With only the encoding repaired, the same invocation must change the file.
    fs::write(&config, b"[format]\nline-ending = 'lf' # ok\n").unwrap();
    let out = run(root, &["a.verse", "--write"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(fs::read(&source).unwrap(), b"A := 1\n");
}

#[test]
fn stdin_virtual_path_selects_configuration_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "sub/verse.toml", "[format]\nline-ending='crlf'\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(["-", "--stdin-filepath", "sub/virtual.verse"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"A:=1\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"A := 1\r\n");
    assert!(!root.join("sub/virtual.verse").exists());
}

#[test]
fn diff_is_non_mutating_and_color_is_opt_in_for_redirects() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "a.verse", "A:=1\n");
    let before = fs::metadata(root.join("a.verse"))
        .unwrap()
        .modified()
        .unwrap();
    let out = run(root, &[".", "--diff"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let diff = String::from_utf8(out.stdout).unwrap();
    assert!(diff.contains("--- a/a.verse"));
    assert!(diff.contains("+A := 1"));
    assert!(!diff.contains('\x1b'));
    assert!(
        run(root, &[".", "--diff", "--color", "always"])
            .stdout
            .contains(&27)
    );
    assert_eq!(fs::read(root.join("a.verse")).unwrap(), b"A:=1\n");
    assert_eq!(
        fs::metadata(root.join("a.verse"))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}

#[test]
fn diff_reports_line_ending_conversions_without_writing() {
    let cases = [
        ("crlf", "A := 1\r\nB := 2\n", "A := 1\r\nB := 2\r\n", 1),
        ("lf", "A := 1\r\nB := 2\n", "A := 1\nB := 2\n", 1),
        ("crlf", "A := 1\n", "A := 1\r\n", 1),
        ("lf", "A := 1\r\n", "A := 1\n", 1),
        ("crlf", "A:=1\r\n", "A := 1\r\n", 0),
        ("crlf", "A:=1", "A := 1\r\n", 0),
        (
            "crlf",
            "A := 1\r\n\n\r\nB := 2\r\n",
            "A := 1\r\n\r\nB := 2\r\n",
            1,
        ),
        ("lf", "A := 1\n\n\r\nB := 2\n", "A := 1\n\nB := 2\n", 0),
        ("preserve", "A:=1\r\nB:=2\n", "A := 1\r\nB := 2\n", 0),
        (
            "preserve",
            "A := 1\r\n\r\n\nB := 2\r\n",
            "A := 1\r\n\r\nB := 2\r\n",
            0,
        ),
    ];
    for (policy, input, expected, notes) in cases {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        put(
            root,
            "verse.toml",
            &format!("[format]\nline-ending='{policy}'\n"),
        );
        put(root, "a.verse", input);

        let out = run(root, &["a.verse", "--diff", "--color", "never"]);
        assert_eq!(out.status.code(), Some(1), "{policy}, {input:?}: {out:?}");
        let diff = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            diff.lines()
                .filter(|line| *line == "# line endings changed (CRLF/LF)")
                .count(),
            notes,
            "{policy}, {input:?}: {diff}"
        );
        assert_eq!(fs::read(root.join("a.verse")).unwrap(), input.as_bytes());

        let out = run(root, &["a.verse"]);
        assert_eq!(out.status.code(), Some(0), "{policy}, {input:?}: {out:?}");
        assert_eq!(out.stdout, expected.as_bytes(), "{policy}, {input:?}");
    }
}

#[test]
fn diff_does_not_report_conversion_when_only_the_lf_blank_line_is_removed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    put(root, "verse.toml", "[format]\nline-ending = 'crlf'\n");
    let input = "A := 1\r\n\r\n\nB := 2\r\n";
    put(root, "sample.verse", input);

    let out = run(root, &["sample.verse", "--diff", "--color", "never"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let diff = String::from_utf8(out.stdout).unwrap();
    assert!(!diff.contains("# line endings changed (CRLF/LF)"), "{diff}");
    assert_eq!(
        fs::read(root.join("sample.verse")).unwrap(),
        input.as_bytes()
    );

    let out = run(root, &["sample.verse"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(out.stdout, b"A := 1\r\n\r\nB := 2\r\n");
}

#[test]
fn errors_override_differences_and_zero_targets_is_not_success() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    assert_eq!(run(root, &[".", "--check"]).status.code(), Some(2));
    assert_eq!(run(root, &["*.verse", "--check"]).status.code(), Some(2));
    put(root, "a.verse", "A:=1\n");
    put(root, "z.verse", "<# not closed\n");
    let out = run(root, &[".", "--check"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}
