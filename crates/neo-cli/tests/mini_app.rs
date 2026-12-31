#![cfg(unix)]
//! `neo app` against a stand-in PM2 that runs the real Node process.
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const SERVER: &str = r#"import http from 'node:http'; import fs from 'node:fs';
if (process.env.SHELL_SECRET) process.exit(3);
const { port, token } = JSON.parse(fs.readFileSync(process.env.NEO_APP_RUN));
fs.appendFileSync(process.env.NEO_APP_DATA + '/started', 'x');
http.createServer((q, r) => { if (q.headers.authorization !== 'Bearer ' + token) { r.writeHead(401); return r.end(); } r.end(JSON.stringify({ id: process.env.NEO_APP_ID })); }).listen(port, '127.0.0.1');"#;
const PM2: &str = r#"#!/bin/sh
pid="$HOME/pm2.pid"
if [ "$1" = delete ]; then [ -f "$pid" ] || exit 1; kill "$(cat "$pid")" 2>/dev/null; rm -f "$pid"; exit 0; fi
[ "$1" = start ] || exit 9
node "$2" >/dev/null 2>&1 &
echo $! > "$pid"
"#;

struct Fixture {
    temp: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        let f = Self {
            temp: tempfile::tempdir().unwrap(),
        };
        for dir in [
            "home",
            "bin",
            "harness/apps",
            "harness/agents",
            "harness/skills",
        ] {
            fs::create_dir_all(f.path(dir)).unwrap();
        }
        fs::write(f.path("bin/pm2"), PM2).unwrap();
        fs::set_permissions(f.path("bin/pm2"), fs::Permissions::from_mode(0o755)).unwrap();
        f.source(SERVER, "one");
        f
    }
    fn path(&self, name: &str) -> PathBuf {
        self.temp.path().canonicalize().unwrap().join(name)
    }
    fn data(&self, name: &str) -> PathBuf {
        self.path("home/.neo/data/mini-apps/demo-app").join(name)
    }
    fn source(&self, server: &str, page: &str) {
        let app = self.path("harness/apps/demo-app");
        for dir in ["web/owner", "web/guest", "server", "test"] {
            fs::create_dir_all(app.join(dir)).unwrap();
        }
        let manifest = r#"{"schema":1,"id":"demo-app","title":"Demo","detail":"A demo","mark":"D","color":"mint","guest":true,"server":"server/main.mjs"}"#;
        fs::write(app.join("mini-app.json"), manifest).unwrap();
        fs::write(app.join("web/owner/index.html"), page).unwrap();
        fs::write(app.join("web/guest/index.html"), "guest").unwrap();
        fs::write(app.join("server/main.mjs"), server).unwrap();
        fs::write(app.join("test/private.txt"), "never packaged").unwrap();
    }
    fn call(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.path("bin").display(),
            std::env::var("PATH").unwrap()
        );
        Command::new(env!("CARGO_BIN_EXE_neo-rs"))
            .arg("app")
            .args(args)
            .env_remove("NEO_HOME")
            .env("HOME", self.path("home"))
            .env("NEO_HARNESS_ROOT", self.path("harness"))
            .env("SHELL_SECRET", "must not reach the app")
            .env("PATH", path)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let out = self.call(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn err(&self, args: &[&str]) -> String {
        let out = self.call(args);
        assert!(!out.status.success(), "{args:?} should fail");
        String::from_utf8_lossy(&out.stderr).to_string()
    }
    fn page(&self, digest: &Value) -> String {
        let root = self.path("home/.neo/versions/mini-apps/demo-app");
        fs::read_to_string(
            root.join(digest.as_str().unwrap())
                .join("web/owner/index.html"),
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.call(&["stop", "demo-app", "--apply"]);
    }
}
fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn installs_updates_and_rolls_back_from_the_harness_folder() {
    let f = Fixture::new();
    assert_eq!(f.ok(&["list"])[0]["installed"], false);
    let one = f.ok(&["install", "demo-app", "--apply"]);
    assert_eq!(
        (&one["server"], &one["path"]),
        (&"running".into(), &"/apps/demo-app/".into())
    );
    let version = f
        .path("home/.neo/versions/mini-apps/demo-app")
        .join(one["active"].as_str().unwrap());
    assert!(!version.join("test").exists());
    assert_eq!(
        (mode(&f.data("run.json")), mode(&f.data("files"))),
        (0o600, 0o700)
    );

    // Starting something that already runs changes nothing.
    let run = fs::read(f.data("run.json")).unwrap();
    f.ok(&["start", "demo-app", "--apply"]);
    assert_eq!(fs::read(f.data("run.json")).unwrap(), run);

    fs::write(f.data("files/kept.txt"), "mine").unwrap();
    f.source(SERVER, "two");
    let two = f.ok(&["install", "demo-app", "--apply"]);
    assert_eq!(
        (f.page(&two["active"]).as_str(), &two["previous"]),
        ("two", &one["active"])
    );
    let back = f.ok(&["rollback", "demo-app", "--apply"]);
    assert_eq!(
        (&back["active"], &back["server"]),
        (&one["active"], &"running".into())
    );

    f.ok(&["remove", "demo-app", "--apply"]);
    assert!(!f.data("install.json").exists() && !f.data("run.json").exists());
    assert_eq!(
        fs::read_to_string(f.data("files/kept.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn a_version_that_does_not_start_gives_way_to_the_former_one() {
    let f = Fixture::new();
    let one = f.ok(&["install", "demo-app", "--apply"]);
    f.source("process.exit(1)", "broken");
    assert!(f
        .err(&["install", "demo-app", "--apply"])
        .contains("former version is running again"));
    let now = f.ok(&["status", "demo-app"]);
    assert_eq!(
        (&now["active"], &now["server"]),
        (&one["active"], &"running".into())
    );
}

#[test]
fn every_app_folder_in_the_harness_is_valid_and_entries_need_no_install() {
    let f = Fixture::new();
    let entry = |opens: &str| {
        format!(
            r#"{{"schema":1,"id":"old-app","title":"Old","detail":"d","mark":"O","color":"ink","order":5,"opens":"{opens}"}}"#
        )
    };
    let file = f.path("harness/apps/old-app/mini-app.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, entry("/old-app/")).unwrap();
    let rows = f.ok(&["list"]);
    let old = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "old-app")
        .unwrap();
    assert_eq!(old["path"], "/old-app/");
    assert!(f
        .err(&["install", "old-app", "--apply"])
        .contains("nothing to install"));
    for bad in [
        "https://evil.example/",
        "//evil.example",
        "/a?b",
        "/",
        "/apps/demo-app/",
    ] {
        fs::write(&file, entry(bad)).unwrap();
        assert!(
            f.ok(&["list"]).to_string().contains("must be a plain path"),
            "{bad}"
        );
    }

    let harness = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_neo-rs"))
        .args(["app", "list"])
        .env_remove("NEO_HOME")
        .env("HOME", f.path("home"))
        .env("NEO_HARNESS_ROOT", &harness)
        .output()
        .unwrap();
    let shipped: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        shipped.as_array().unwrap().len(),
        fs::read_dir(harness.join("apps"))
            .unwrap()
            .flatten()
            .filter(|e| e.path().join("mini-app.json").exists())
            .count()
    );
    assert!(
        shipped
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["error"].is_null()),
        "{shipped}"
    );
}

#[test]
fn refuses_unsafe_or_unconfirmed_requests() {
    let f = Fixture::new();
    for args in [
        vec!["install", "demo-app"],
        vec!["install", "../demo-app", "--apply"],
        vec!["start", "demo-app", "--apply"],
        vec!["status", "../../x"],
        vec![],
    ] {
        f.err(&args);
    }
    let app = f.path("harness/apps/demo-app");
    std::os::unix::fs::symlink("/etc/hosts", app.join("web/owner/hosts")).unwrap();
    assert!(f
        .err(&["install", "demo-app", "--apply"])
        .contains("links are not allowed"));
    fs::remove_file(app.join("web/owner/hosts")).unwrap();
    fs::write(app.join("web/owner/.env"), "x").unwrap();
    assert!(f
        .err(&["install", "demo-app", "--apply"])
        .contains("not allowed"));
    assert!(!f.data("install.json").exists());
}

#[test]
fn packages_shared_code_and_checked_libraries() {
    let f = Fixture::new();
    let apps = f.path("harness/apps");
    fs::create_dir_all(apps.join("_shared")).unwrap();
    fs::write(apps.join("_shared/service.mjs"), "export const one = 1;").unwrap();
    let map = r##"{"type":"module","imports":{"#service":"./_shared/service.mjs"}}"##;
    fs::write(apps.join("package.json"), map).unwrap();
    let app = apps.join("demo-app");
    let manifest = |digest: &str| {
        let vendor = format!(
            r#"{{"file":"web/owner/lib.mjs","url":"https://localhost:9/lib.mjs","sha256":"{digest}"}}"#
        );
        let text = format!(
            r#"{{"schema":1,"id":"demo-app","title":"Demo","detail":"d","mark":"D","color":"mint","server":"server/main.mjs","was":"/demo/","allows":["camera"],"native":["desk"],"vendor":[{vendor}]}}"#
        );
        fs::write(app.join("mini-app.json"), text).unwrap();
    };
    f.source(
        &format!("import {{ one }} from '#service'; if (one !== 1) process.exit(4);{SERVER}"),
        "one",
    );
    fs::write(app.join("web/owner/lib.mjs"), "lib").unwrap();
    manifest(&"0".repeat(64));
    assert!(f
        .err(&["install", "demo-app", "--apply"])
        .contains("not the vendored file"));
    manifest("76b5a357391276b282a516f54f48ef3c207f46d8192dc58c208d5183d38415f8");
    assert_eq!(
        f.ok(&["install", "demo-app", "--apply"])["server"],
        "running"
    );

    // Not in the repository: an update takes it from the installed version.
    fs::remove_file(app.join("web/owner/lib.mjs")).unwrap();
    fs::write(app.join("web/owner/index.html"), "two").unwrap();
    let two = f.ok(&["install", "demo-app", "--apply"]);
    let package = f
        .path("home/.neo/versions/mini-apps/demo-app")
        .join(two["active"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(package.join("web/owner/lib.mjs")).unwrap(),
        "lib"
    );
    assert!(package.join("_shared/service.mjs").exists());
    manifest(&"0".repeat(64));
    assert!(f
        .err(&["install", "demo-app", "--apply"])
        .contains("Cannot download"));
    for bad in [r#""allows":["microphone"]"#, r#""was":"/apps/x/""#] {
        let text = format!(
            r#"{{"schema":1,"id":"demo-app","title":"D","detail":"d","mark":"D","color":"mint",{bad}}}"#
        );
        fs::write(app.join("mini-app.json"), text).unwrap();
        f.err(&["install", "demo-app", "--apply"]);
    }
}

#[test]
fn each_app_owns_its_kinds_of_file_and_no_two_share_one() {
    let f = Fixture::new();
    let write = |id: &str, files: &str| {
        let app = f.path("harness/apps").join(id);
        for dir in ["web/owner", "server"] {
            fs::create_dir_all(app.join(dir)).unwrap();
        }
        let text = format!(
            r#"{{"schema":1,"id":"{id}","title":"T {id}","detail":"d","mark":"T","color":"mint","server":"server/main.mjs","files":{files}}}"#
        );
        fs::write(app.join("mini-app.json"), text).unwrap();
        fs::write(app.join("web/owner/index.html"), "x").unwrap();
        fs::write(app.join("server/main.mjs"), SERVER).unwrap();
    };
    write("plan-app", r#"[{"ext":".rp.json","type":"record-plan","label":"Plan"}]"#);
    let installed = f.ok(&["install", "plan-app", "--apply"]);
    assert_eq!(installed["server"], "running");

    // A second app may not claim the same extension, installed or not.
    write("copy-app", r#"[{"ext":".rp.json","type":"other"}]"#);
    assert!(f
        .err(&["install", "copy-app", "--apply"])
        .contains(".rp.json is already claimed by the mini app plan-app"));
    assert!(!f
        .path("home/.neo/data/mini-apps/copy-app/install.json")
        .exists());
    let clash = f.ok(&["files"]);
    assert_eq!(clash["conflicts"][0]["ext"], ".rp.json");

    write("copy-app", r#"[{"ext":".mc.md","type":"markcut"}]"#);
    let registry = f.ok(&["files"]);
    assert_eq!(registry["conflicts"], serde_json::json!([]));
    let kinds = registry["kinds"].as_array().unwrap();
    assert_eq!(kinds.len(), 2);
    assert_eq!(
        (&kinds[1]["app"], &kinds[1]["label"], &kinds[1]["path"]),
        (&"plan-app".into(), &"Plan".into(), &"/apps/plan-app/".into())
    );

    // Which app opens a file, and where, inside the Neo Projects folder.
    let root = f.path("projects");
    fs::create_dir_all(root.join("demo/a b")).unwrap();
    let file = root.join("demo/a b/Shot.RP.json");
    fs::write(&file, "{}").unwrap();
    let call = |path: &Path| {
        Command::new(env!("CARGO_BIN_EXE_neo-rs"))
            .args(["app", "files"])
            .arg(path)
            .env_remove("NEO_HOME")
            .env("HOME", f.path("home"))
            .env("NEO_HARNESS_ROOT", f.path("harness"))
            .env("NEO_ROOT", &root)
            .output()
            .unwrap()
    };
    let opened: Value = serde_json::from_slice(&call(&file).stdout).unwrap();
    assert_eq!(
        (&opened["app"], &opened["open"]),
        (
            &"plan-app".into(),
            &"/apps/plan-app/?file=demo/a%20b/Shot.RP.json".into()
        )
    );
    let elsewhere = f.path("else.rp.json");
    fs::write(&elsewhere, "{}").unwrap();
    let outside: Value = serde_json::from_slice(&call(&elsewhere).stdout).unwrap();
    assert!(outside["open"].is_null() && outside["note"].is_string());
    assert!(!call(&f.path("plain.json")).status.success());

    for bad in [
        r#"[{"ext":".json","type":"x"}]"#,
        r#"[{"ext":"rp.json","type":"x"}]"#,
        r#"[{"ext":".RP.json","type":"x"}]"#,
        r#"[{"ext":".rp.json","type":"Bad Type"}]"#,
        r#"[{"ext":".a.json","type":"x"},{"ext":".a.json","type":"y"}]"#,
    ] {
        write("copy-app", bad);
        assert!(
            f.err(&["install", "copy-app", "--apply"])
                .contains("files"),
            "{bad}"
        );
    }
    let _ = f.call(&["stop", "plan-app", "--apply"]);
}
