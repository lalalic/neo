#![cfg(unix)]
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output, Stdio},
    sync::mpsc::{channel, Receiver},
    thread,
};

struct Seen {
    line: String,
    headers: String,
    body: Value,
}

/// Answers each request in order on a loopback port, recording what arrived.
fn service(replies: Vec<(u16, Value)>) -> (u16, Receiver<Seen>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for (status, reply) in replies {
            let (stream, _) = socket.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = String::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                headers.push_str(&h.to_ascii_lowercase());
            }
            let size = headers
                .lines()
                .find_map(|h| h.strip_prefix("content-length:"))
                .map_or(0, |v| v.trim().parse().unwrap());
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            tx.send(Seen {
                line,
                headers,
                body: serde_json::from_slice(&body).unwrap(),
            })
            .unwrap();
            let text = reply.to_string();
            write!(reader.get_mut(), "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}", text.len()).unwrap();
        }
    });
    (port, rx)
}

fn secret(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

fn call(home: &Path, neos: u16, models: u16, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_neo-rs"))
        .arg("model")
        .args(args)
        .current_dir(home)
        .env("HOME", home)
        .env("NEO_HOME", home.join(".neo"))
        .env("NEO_NEOS_STATE", home)
        .env("NEO_NEOS_PORT", neos.to_string())
        .env("NEO_MODELS_PORT", models.to_string())
        .env("NEO_MODELS_TOKEN_FILE", home.join("token"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that rejects its arguments may exit before reading this.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}
fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}
fn parsed(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", text(out)))
}
fn home() -> (tempfile::TempDir, String, String) {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join(".neo/data/app")).unwrap();
    fs::write(tmp.path().join(".neo/layout-v1"), "1\n").unwrap();
    let (owner, token) = ("a1".repeat(24), "models-key-for-this-test-only".to_string());
    secret(&tmp.path().join("owner.key"), &owner);
    secret(&tmp.path().join("token"), &token);
    (tmp, owner, token)
}

#[test]
fn direct_models_return_the_finished_response_without_showing_the_key() {
    let (tmp, _, token) = home();
    let (port, seen) = service(vec![(
        200,
        json!({"status":"completed","output_text":"hi"}),
    )]);
    let out = call(
        tmp.path(),
        9,
        port,
        &["create"],
        r#"{"model":"claude/claude-sonnet-5-6","input":"hello"}"#,
    );
    // Port 9 is refused only when a neo/HOSTs request asks for it.
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(parsed(&out)["output_text"], "hi");
    let seen = seen.recv().unwrap();
    assert!(seen
        .line
        .starts_with("POST /neo-model/v1/responses HTTP/1.1"));
    assert!(seen
        .headers
        .contains(&format!("authorization: bearer {token}")));
    assert_eq!(seen.body["input"], "hello");
    assert!(!text(&out).contains(&token));
}

#[test]
fn pool_models_use_the_owner_session_and_poll_by_id() {
    let (tmp, owner, _) = home();
    let id = format!("resp_dots_{}", "0f".repeat(24));
    let login = || (200, json!({"session":"b2".repeat(24)}));
    let (port, seen) = service(vec![
        login(),
        (202, json!({"id":id,"status":"queued"})),
        login(),
        (200, json!({"id":id,"status":"completed"})),
    ]);
    let out = call(
        tmp.path(),
        port,
        9999,
        &["create", "--key", "scene-1"],
        r#"{"model":"neo/dots","input":"draw"}"#,
    );
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(parsed(&out)["id"], json!(id));
    assert_eq!(seen.recv().unwrap().body["key"], json!(owner));
    let create = seen.recv().unwrap();
    assert!(create.line.starts_with("POST /owner/model "));
    assert_eq!(
        create.body,
        json!({"action":"create","body":{"model":"neo/dots","input":"draw"},"key":"scene-1"})
    );
    assert!(!text(&out).contains(&owner) && !text(&out).contains(&"b2".repeat(24)));

    let out = call(tmp.path(), port, 9999, &["get", &id], "");
    assert_eq!(parsed(&out)["status"], "completed");
    seen.recv().unwrap();
    assert_eq!(seen.recv().unwrap().body, json!({"action":"get","id":id}));
}

#[test]
fn files_go_beside_the_request_to_their_own_route() {
    let (tmp, _, _) = home();
    let id = format!("resp_dots_{}", "0f".repeat(24));
    let (port, seen) = service(vec![
        (200, json!({"session":"b2".repeat(24)})),
        (202, json!({"id":id})),
    ]);
    let ask = r#"{"model":"neo/dots","input":"draw"}"#;
    let files = [
        "create",
        "--out",
        "/x/new.png",
        "--ref",
        "/x/a.jpg",
        "--ref",
        "/x/b.jpg",
    ];
    let out = call(tmp.path(), port, 9999, &files, ask);
    assert!(out.status.success(), "{}", text(&out));
    seen.recv().unwrap();
    let create = seen.recv().unwrap();
    assert!(create.line.starts_with("POST /owner/model-files "));
    assert_eq!(
        create.body,
        json!({"action":"create","body":{"model":"neo/dots","input":"draw"},
            "files":{"output":"/x/new.png","references":["/x/a.jpg","/x/b.jpg"]}})
    );
    // A picture to look at without a file to write, half an option, or a model that writes no files.
    for (args, body) in [
        (&["create", "--ref", "/x/a.jpg"][..], ask),
        (&["create", "--out"][..], ask),
        (
            &["create", "--out", "/x/new.png"][..],
            r#"{"model":"claude/x","input":"a"}"#,
        ),
    ] {
        let out = call(tmp.path(), 9999, 9999, args, body);
        assert!(!out.status.success(), "{args:?}");
        assert!(!text(&out).contains("Could not reach"), "{args:?}");
    }
}

#[test]
fn a_rejection_keeps_its_status_and_fails_the_command() {
    let (tmp, _, _) = home();
    let (port, _seen) = service(vec![(
        503,
        json!({"error":{"message":"no worker","type":"x"}}),
    )]);
    let out = call(
        tmp.path(),
        9999,
        port,
        &["create"],
        r#"{"model":"claude/x","input":"hello"}"#,
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        parsed(&out),
        json!({"error":{"message":"no worker","status":503}})
    );
}

#[test]
fn unsafe_or_malformed_calls_stop_before_any_connection() {
    let (tmp, _, _) = home();
    let body = r#"{"model":"claude/x","input":"hello"}"#;
    for (args, input) in [
        (&["get", "resp_dots_../../owner"][..], ""),
        (&["create"][..], "not json"),
        (&["create", "--key", "k"][..], body),
        (
            &["create"][..],
            r#"{"model":"claude/x","input":"a","stream":true}"#,
        ),
        (&["delete"][..], body),
    ] {
        let out = call(tmp.path(), 9999, 9999, args, input);
        assert!(!out.status.success(), "{args:?}");
        assert!(!text(&out).contains("Could not reach"), "{args:?}");
    }
    fs::set_permissions(tmp.path().join("token"), fs::Permissions::from_mode(0o644)).unwrap();
    let out = call(tmp.path(), 9999, 9999, &["create"], body);
    assert!(text(&out).contains("owner-private"), "{}", text(&out));
}

#[test]
fn cosyvoice_speaks_through_the_signed_in_bailian_cli() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let bl = home.join("bl");
    // A stand-in that notes its arguments and writes what follows --out.
    fs::write(
        &bl,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$HOME/args\"\necho 'https://signed.example/secret'\nfor a; do last=$a; done\ncase \"$*\" in *fail*) exit 3;; esac\nprintf sound > \"$last\"\n",
    )
    .unwrap();
    fs::set_permissions(&bl, fs::Permissions::from_mode(0o700)).unwrap();
    let say = |body: Value| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_neo-rs"))
            .args(["model", "create"])
            .env("HOME", home)
            .env("NEO_BL_BIN", &bl)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(body.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let file = home.join("a.mp3");
    let ask = json!({"model":"cosyvoice/cosyvoice-v3-flash","input":"--out is text","voice":"longanyang","rate":0.9,"output_path":file});
    let out = say(ask.clone());
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("completed") && !text.contains("signed.example"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "sound");
    let args = fs::read_to_string(home.join("args")).unwrap();
    assert!(args.contains("--text=--out is text\n") && args.contains("--rate\n0.9\n"));
    // Nothing is overwritten, and what the CLI cannot do is reported as an error.
    assert!(!say(ask.clone()).status.success());
    let mut bad = ask.clone();
    bad["output_path"] = json!(home.join("b.mp3"));
    bad["input"] = json!("fail");
    let out = say(bad);
    assert_eq!(out.status.code(), Some(1));
    assert!(!String::from_utf8(out.stdout)
        .unwrap()
        .contains("signed.example"));
    for (key, value) in [
        ("voice", json!("--x")),
        ("output_path", json!("c.mp3")),
        ("rate", json!(9)),
        ("model", json!("cosyvoice/other")),
    ] {
        let mut bad = ask.clone();
        bad["output_path"] = json!(home.join("c.mp3"));
        bad[key] = value;
        assert!(!say(bad).status.success(), "{key}");
    }
}
