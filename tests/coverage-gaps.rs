//! Self-authored practical shapes, not copied project code or compiler evidence.
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn practical_syntax_has_golden_output_and_is_idempotent() {
    for (source, expected) in [
        ("using { Demo.Helpers }\n", "using { Demo.Helpers }\n"),
        (
            "using { Demo.Helpers.More }\n",
            "using { Demo.Helpers.More }\n",
        ),
        ("using { Helpers }\n", "using { Helpers }\n"),
        (
            "shade := enum{\n    Light,\n    Dark\n}\n",
            "shade := enum{\n    Light,\n    Dark\n}\n",
        ),
        (
            "shade := enum{Light,Dark}\n",
            "shade := enum{Light, Dark}\n",
        ),
        (
            "F():void =\n  Label:string=\"hello\"\n",
            "F():void =\n    Label:string = \"hello\"\n",
        ),
        (
            "F():void =\n    Count := 1\n    Label:string=\"{Count}\"\n",
            "F():void =\n    Count := 1\n    Label:string = \"{Count}\"\n",
        ),
        ("Count:int=1\n", "Count:int = 1\n"),
        (
            "Empty<public>:=class():\n  Value : int=1\n",
            "Empty<public> := class():\n    Value:int = 1\n",
        ),
        (
            "Check():void=\n    if:\n        Value:=1\n    then:\n        Print(\"ok\")\n",
            "Check():void =\n    if:\n        Value := 1\n    then:\n        Print(\"ok\")\n",
        ),
        (
            "Build():void=\n  Canvas:canvas=canvas:\n    Slots:=array:\n      canvas_slot:\n        ZOrder:={Z:=5}\n",
            "Build():void =\n    Canvas:canvas = canvas:\n        Slots := array:\n            canvas_slot:\n                ZOrder := {Z := 5}\n",
        ),
        (
            "F():void=\n  if (set Values[Index] = Value):\n    Print(\"ok\")\n",
            "F():void =\n    if (set Values[Index] = Value):\n        Print(\"ok\")\n",
        ),
        (
            "F():void=\n  for (Key -> Value : Values):\n    Print(Value)\n",
            "F():void =\n    for (Key -> Value : Values):\n        Print(Value)\n",
        ),
        (
            "F():void=\n  for (I:=1..3):\n    Print(I)\n",
            "F():void =\n    for (I := 1..3):\n        Print(I)\n",
        ),
        // Dot control bodies are parsed, not converted: the dot stays where the
        // author wrote it, and re-formatting the result is a no-op.
        (
            "F():void=\n  if (true). Print(\"y\")\n  for (I:=0..3). Print(\"z\")\n",
            "F():void =\n    if (true). Print(\"y\")\n    for (I := 0..3). Print(\"z\")\n",
        ),
    ] {
        for source in [source, expected] {
            let dir = tempfile::tempdir().unwrap();
            let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
                .current_dir(dir.path())
                .arg("-")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(source.as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert_eq!(out.status.code(), Some(0), "{source}: {out:?}");
            assert_eq!(out.stdout, expected.as_bytes(), "{source}");
            assert!(out.stderr.is_empty());
        }
    }
}

/// The `shallow-indentation` / `indentation-depth-251` fixture shape from
/// `tests/docs-drift.rs::deep_indentation(251)`.
fn shallow_indentation_source() -> String {
    let mut source = String::from("F():void =\n");
    for level in 1..=251 {
        source.push_str(&"    ".repeat(level));
        source.push_str("if (true):\n");
    }
    source.push_str(&"    ".repeat(252));
    source.push_str("Print(\"deep\")\n");
    source
}

/// Exact golden stdout for the 251-level indentation fixture: every one of the
/// 251 `if (true):` levels keeps its four-space indentation and the final
/// `Print("deep")` stays at level 252.
fn shallow_indentation_golden_output() -> String {
    let mut lines = Vec::with_capacity(253);
    lines.push("F():void =".to_owned());
    for level in 1..=251 {
        lines.push(format!("{}if (true):", "    ".repeat(level)));
    }
    lines.push(format!("{}Print(\"deep\")", "    ".repeat(252)));
    lines.join("\n") + "\n"
}

#[test]
fn shallow_indentation_has_golden_output_and_is_idempotent() {
    let source = shallow_indentation_source();
    let expected = shallow_indentation_golden_output();

    let dir = tempfile::tempdir().unwrap();
    let run = |input: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
            .current_dir(dir.path())
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };

    let out = run(&source);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(
        out.stdout,
        expected.as_bytes(),
        "shallow-indentation golden output"
    );
    assert!(out.stderr.is_empty());

    let first = String::from_utf8(out.stdout).expect("formatter output must be UTF-8");
    let second = run(&first);
    assert_eq!(second.status.code(), Some(0), "{second:?}");
    assert_eq!(
        second.stdout,
        first.as_bytes(),
        "shallow-indentation idempotence"
    );
    assert!(second.stderr.is_empty());
}

#[test]
fn extreme_indentation_fails_closed_without_scanner_serialization_overflow() {
    let mut source = String::from("F():void =\n");
    for level in 1..=260 {
        source.push_str(&"    ".repeat(level));
        source.push_str("if (true):\n");
    }
    source.push_str(&"    ".repeat(261));
    source.push_str("Print(\"deep\")\n");

    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(dir.path())
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
}
