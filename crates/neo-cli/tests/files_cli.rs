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

#[test]
fn browse_is_explicit_and_does_not_survive_unmount() {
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
    let public = home.join("public");
    fs::create_dir(&public).unwrap();
    let mount = || ok(home, &["files", "mount", "demo", public.to_str().unwrap()]);
    mount();
    assert_eq!(ok(home, &["files", "browse", "list"]).trim(), "[]");
    assert!(!run(home, &["files", "browse", "enable", "demo"])
        .status
        .success());
    assert!(!app.join("file-browse.json").exists());
    assert!(
        !run(home, &["files", "browse", "enable", "other", "--public"])
            .status
            .success()
    );
    let result: serde_json::Value = serde_json::from_str(&ok(
        home,
        &["files", "browse", "enable", "demo", "--public"],
    ))
    .unwrap();
    assert_eq!(result["url"], "https://share.example.com/files/demo/");
    assert_eq!(result["visibility"], "public");
    let mounts: serde_json::Value = serde_json::from_str(&ok(home, &["files", "list"])).unwrap();
    assert_eq!(
        mounts["demo"],
        public.canonicalize().unwrap().to_str().unwrap()
    );
    assert!(ok(home, &["files", "browse", "list"]).contains("demo"));
    ok(home, &["files", "unmount", "demo"]);
    mount();
    assert_eq!(ok(home, &["files", "browse", "list"]).trim(), "[]");
    ok(home, &["files", "browse", "enable", "demo", "--public"]);
    ok(home, &["files", "browse", "disable", "demo"]);
    assert_eq!(ok(home, &["files", "browse", "list"]).trim(), "[]");
    fs::write(app.join("file-browse.json"), "malformed").unwrap();
    assert!(ok(home, &["files", "unmount", "demo"]).contains("unmounted"));
    assert_eq!(ok(home, &["files", "list"]).trim(), "{}");
}
