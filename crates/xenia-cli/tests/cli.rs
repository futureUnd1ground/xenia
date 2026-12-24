use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn call(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xenia"))
        .env("XENIA_HOME", home)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn headless_replaces_utf8_transactionally() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("file.rs");
    let path = file.to_str().unwrap();
    fs::write(&file, "🦀\r\nα\n").unwrap();
    let invalid = call(dir.path(), &["--headless", "replace", "1", "3", "x", path]);
    assert!(!invalid.status.success());
    assert_eq!(fs::read_to_string(&file).unwrap(), "🦀\r\nα\n");
    let edit = call(
        dir.path(),
        &["--headless", "replace", "0", "4", "Привет", path],
    );
    assert!(
        edit.status.success(),
        "{}",
        String::from_utf8_lossy(&edit.stderr)
    );
    let cat = call(dir.path(), &["--headless", "cat", path]);
    assert_eq!(String::from_utf8(cat.stdout).unwrap(), "Привет\r\nα\n");
    let info = call(dir.path(), &["--headless", "info", path]);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&info.stdout).unwrap()["lines"],
        3
    );
}

#[test]
fn extensions_respect_profile_and_explicit_grants() {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("extension");
    fs::create_dir(&package).unwrap();
    fs::write(
        package.join("extension.toml"),
        "id='uppercase'\nversion='1.0'\napi=1\nruntime='lua'\nentry='main.lua'\n",
    )
    .unwrap();
    fs::write(
        package.join("main.lua"),
        "return {replacement=document:upper()}",
    )
    .unwrap();
    let document = dir.path().join("code.txt");
    fs::write(&document, "xenia").unwrap();
    let home = dir.path().join("profiles");
    let install = call(
        &home,
        &[
            "--profile",
            "work",
            "extension",
            "install",
            package.to_str().unwrap(),
        ],
    );
    assert!(
        install.status.success(),
        "{}",
        String::from_utf8_lossy(&install.stderr)
    );
    let failed = call(
        &home,
        &[
            "--profile",
            "work",
            "extension",
            "run",
            "uppercase",
            document.to_str().unwrap(),
        ],
    );
    assert!(!failed.status.success());
    assert!(
        call(
            &home,
            &[
                "--profile",
                "work",
                "extension",
                "grant",
                "uppercase",
                "--read-document",
                "--propose-edit"
            ]
        )
        .status
        .success()
    );
    let run = call(
        &home,
        &[
            "--profile",
            "work",
            "extension",
            "run",
            "uppercase",
            document.to_str().unwrap(),
        ],
    );
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&run.stdout).unwrap()["replacement"],
        "XENIA"
    );
    assert_eq!(fs::read_to_string(&document).unwrap(), "xenia");
    assert!(call(&home, &["extension", "list"]).stdout.is_empty());
}
