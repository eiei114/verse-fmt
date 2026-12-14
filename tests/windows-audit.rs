#![cfg(windows)]
use std::{
    fs,
    io::Read,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    process::{Command, Stdio},
};
fn run(root: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap()
}
fn run_write(path: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .arg(path)
        .arg("--write")
        .output()
        .unwrap()
}
/// Length in UTF-16 units, which is what MAX_PATH counts. `OsStr::len` measures
/// the internal encoding instead, so a non-ASCII temporary directory would let a
/// length assertion pass below the boundary it names.
fn wide_len(path: &std::path::Path) -> usize {
    path.as_os_str().encode_wide().count()
}
/// Scratch names documented in `docs/write-safety.md`: `.verse-write-*` staged
/// candidates and `.verse-backup-*` recovery directories. A refusal must leave
/// neither behind next to the source it declined to replace.
fn assert_no_stray_scratch(directory: &std::path::Path) {
    let stray: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".verse-backup-") || name.starts_with(".verse-write-"))
        .collect();
    assert!(
        stray.is_empty(),
        "{} retains scratch files: {stray:?}",
        directory.display()
    );
}
#[test]
fn basic_attributes_survive_and_unusual_group_is_refused_without_ownership_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.verse");
    fs::write(&path, b"A:=1\n").unwrap();
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let flags = 2 | 4 | 32 | 8192;
    assert_ne!(
        unsafe {
            windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide.as_ptr(), flags)
        },
        0
    );
    assert!(run(dir.path(), &["a.verse", "--write"]).status.success());
    assert_eq!(
        fs::metadata(&path).unwrap().file_attributes() & flags,
        flags
    );
    fs::write(&path, b"A:=2\n").unwrap();
    let changed=Command::new("pwsh").args(["-NoProfile","-Command","$ErrorActionPreference='Stop'; $a=Get-Acl -LiteralPath $env:VERSE_FILE; $a.SetGroup([Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')); Set-Acl -LiteralPath $env:VERSE_FILE -AclObject $a"])
        .env("VERSE_FILE",&path).output().unwrap();
    assert!(changed.status.success(), "{changed:?}");
    let out = run(dir.path(), &["a.verse", "--write"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("owner/group")
    );
    assert_eq!(fs::read(&path).unwrap(), b"A:=2\n");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
#[test]
fn long_unicode_paths_work_without_truncation_and_oversized_source_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut folder = dir.path().to_path_buf();
    for i in 0..7 {
        folder = folder.join(format!("long-directory-{i}-abcdefghijklmnop"));
    }
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("日本語 😀.verse");
    fs::write(&path, b"A:=1\n").unwrap();
    assert!(path.as_os_str().len() > 260);
    let out = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .arg(&path)
        .arg("--write")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(&path).unwrap(), b"A := 1\n");
    let huge = dir.path().join("large.verse");
    fs::write(&huge, vec![b' '; 8 * 1024 * 1024 + 1]).unwrap();
    let out = run(dir.path(), &["large.verse", "--write"]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(fs::metadata(huge).unwrap().len(), 8 * 1024 * 1024 + 1);
}
#[test]
fn closed_stdout_is_execution_failure_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("a.verse"),
        format!("A:=\"{}\"\n", "x".repeat(1024 * 1024)),
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_verse-fmt"))
        .current_dir(dir.path())
        .arg("a.verse")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut error = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut error)
        .unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(2), "{error}");
    assert!(!error.contains("panicked"));
}
#[test]
fn unicode_directory_write_is_byte_identical_and_preserves_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("日本語 プロジェクト");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("source.verse");
    fs::write(&path, b"A:=1  \n").unwrap();
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let flags = 32 | 8192; // archive, not-content-indexed
    assert_ne!(
        unsafe {
            windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide.as_ptr(), flags)
        },
        0
    );
    let created = fs::metadata(&path).unwrap().created().unwrap();
    let out = run_write(&path);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("checked 1 file(s), changed 1"), "{stderr}");
    assert_eq!(fs::read(&path).unwrap(), b"A := 1\n");
    let metadata = fs::metadata(&path).unwrap();
    assert_eq!(metadata.created().unwrap(), created);
    assert_eq!(metadata.file_attributes() & flags, flags);
    assert_no_stray_scratch(&folder);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    // An already formatted file is not rewritten: identical bytes, same mtime.
    let modified = metadata.modified().unwrap();
    let out = run_write(&path);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("checked 1 file(s), changed 0"), "{stderr}");
    assert_eq!(fs::read(&path).unwrap(), b"A := 1\n");
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    assert_eq!(
        fs::metadata(&path).unwrap().file_attributes() & flags,
        flags
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}
#[test]
fn path_over_240_characters_writes_or_refuses_without_stray_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut folder = dir.path().to_path_buf();
    while wide_len(&folder.join("source.verse")) <= 240 {
        folder = folder.join("long-directory-abcdefghijklmnop");
    }
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("source.verse");
    fs::write(&path, b"A:=1  \n").unwrap();
    assert!(wide_len(&path) > 240, "{}", path.display());
    let out = run_write(&path);
    let (status, stdout) = (out.status, out.stdout);
    let stderr = String::from_utf8(out.stderr).unwrap();
    if status.success() {
        assert!(stdout.is_empty(), "{stderr}");
        assert!(stderr.contains("checked 1 file(s), changed 1"), "{stderr}");
        assert_eq!(fs::read(&path).unwrap(), b"A := 1\n");
    } else {
        // The documented refusal (docs/cli.md exit codes): exit 2, a reason on
        // stderr, no completed-scope summary and no partial write.
        assert_eq!(status.code(), Some(2), "{stderr}");
        assert!(!stderr.trim().is_empty(), "a refusal must name its reason");
        assert!(!stderr.contains("checked "), "{stderr}");
        assert_eq!(fs::read(&path).unwrap(), b"A:=1  \n");
    }
    assert_no_stray_scratch(&folder);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}
#[test]
fn unicode_path_refusal_leaves_no_partial_write_or_backup() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("日本語プロジェクト");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("source.verse");
    fs::write(&path, b"A:=1  \n").unwrap();
    let changed=Command::new("pwsh").args(["-NoProfile","-Command","$ErrorActionPreference='Stop'; $a=Get-Acl -LiteralPath $env:VERSE_FILE; $a.SetGroup([Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')); Set-Acl -LiteralPath $env:VERSE_FILE -AclObject $a"])
        .env("VERSE_FILE",&path).output().unwrap();
    assert!(changed.status.success(), "{changed:?}");
    // The unusual group is refused after the candidate was staged, so this is
    // the refusal that would leak a `.verse-write-*` file if cleanup regressed.
    let out = run_write(&path);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("owner/group"), "{stderr}");
    assert!(!stderr.contains("checked "), "{stderr}");
    assert_eq!(fs::read(&path).unwrap(), b"A:=1  \n");
    assert_no_stray_scratch(&folder);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}
