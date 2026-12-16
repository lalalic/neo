use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_neo-rs"))
        .current_dir(home)
        .env("HOME", home)
        .env("NEO_HOME", home.join(".neo"))
        .args(args)
        .output()
        .unwrap()
}
fn ok(home: &Path, args: &[&str]) -> String {
    let out = run(home, args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn public_mount_lifecycle_is_repository_independent() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let app = home.join(".neo/data/app");
    fs::create_dir_all(&app).unwrap();
    fs::write(home.join(".neo/layout-v1"), "1\n").unwrap();
    fs::write(
        app.join("deployment.json"),
        r#"{"publicHostname":"share.example.com","tunnelMode":"named"}"#,
    )
    .unwrap();
    let shared = home.join("shared videos");
    fs::create_dir(&shared).unwrap();
    let file = shared.join("a #%.mp4");
    fs::write(&file, "hello").unwrap();
    let subfolder = shared.join("clips & demos");
    fs::create_dir(&subfolder).unwrap();
    let hidden_folder = shared.join(".private");
    fs::create_dir(&hidden_folder).unwrap();
    let hidden = shared.join(".hidden");
    fs::write(&hidden, "hidden").unwrap();
    let other = home.join("other");
    fs::create_dir(&other).unwrap();
    assert_eq!(ok(home, &["files", "list"]).trim(), "{}");
    assert!(!app.join("file-mounts.json").exists());
    ok(
        home,
        &["files", "mount", "videos", shared.to_str().unwrap()],
    );
    let mounts: serde_json::Value = serde_json::from_str(&ok(home, &["files", "list"])).unwrap();
    assert_eq!(
        mounts["videos"],
        shared.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(
        ok(home, &["files", "url", file.to_str().unwrap()]).trim(),
        "https://share.example.com/files/videos/a%20%23%25.mp4"
    );
    assert_eq!(
        ok(home, &["files", "url", shared.to_str().unwrap()]).trim(),
        "https://share.example.com/files/videos/"
    );
    assert_eq!(
        ok(home, &["files", "url", subfolder.to_str().unwrap()]).trim(),
        "https://share.example.com/files/videos/clips%20&%20demos/"
    );
    assert!(
        !run(home, &["files", "url", hidden_folder.to_str().unwrap()])
            .status
            .success()
    );
    for args in [
        vec!["files", "mount", "_neoy", shared.to_str().unwrap()],
        vec!["files", "mount", "videos", other.to_str().unwrap()],
        vec!["files", "mount", "bad", "relative"],
        vec!["files", "url", hidden.to_str().unwrap()],
    ] {
        assert!(!run(home, &args).status.success());
    }
    #[cfg(unix)]
    {
        let outside = other.join("outside");
        fs::write(&outside, "private").unwrap();
        let link = shared.join("link");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert!(!run(home, &["files", "url", link.to_str().unwrap()])
            .status
            .success());
    }
    ok(home, &["files", "unmount", "videos"]);
    assert!(file.exists());
    assert!(!run(home, &["files", "url", file.to_str().unwrap()])
        .status
        .success());
    assert_eq!(ok(home, &["files", "list"]).trim(), "{}");
    fs::write(app.join("file-mounts.json"), "bad json").unwrap();
    assert!(!run(
        home,
        &["files", "mount", "videos", shared.to_str().unwrap()]
    )
    .status
    .success());
    assert_eq!(
        fs::read_to_string(app.join("file-mounts.json")).unwrap(),
        "bad json"
    );
}
#[test]
fn legacy_layout_and_pending_migration() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    ok(home, &["files", "mount", "test", home.to_str().unwrap()]);
    assert!(home
        .join("Library/Application Support/NeoY/file-mounts.json")
        .exists());
    fs::create_dir_all(home.join(".neo/state")).unwrap();
    fs::write(home.join(".neo/state/layout-migration.json"), "{}").unwrap();
    assert!(!run(home, &["files", "list"]).status.success());
}
