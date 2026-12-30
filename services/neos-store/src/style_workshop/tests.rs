use super::*;
use crate::{import, Snapshot};
use std::os::unix::fs::{symlink, PermissionsExt};

const KEY: &str = "aabc1234-1234-1234-1234-abcdef012345";
fn fixture() -> (tempfile::TempDir, PathBuf, Art, Connection) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let fixture = json!({"version":2,"seats":[{"id":"a".repeat(48),"source":"dot-worker","slot":1,"generation":1,"mode":"api","state":"waiting","api":{"runId":"b".repeat(48),"heartbeat":1000},"run":{"id":"b".repeat(48),"worker":"/root/synthetic-art"},"messages":[]}]});
    let db = root.join("neos.db");
    import(
        &Snapshot::from_bytes(&serde_json::to_vec(&fixture).unwrap()).unwrap(),
        &db,
    )
    .unwrap();
    let c = Connection::open(db).unwrap();
    let art = Art::new(&root);
    (tmp, root, art, c)
}
fn create() -> Value {
    json!({"action":"generate","key":KEY,"style":1,"prompt":"A pear under a paper umbrella.","png":null})
}
fn pixel() -> Vec<u8> {
    let mut b = Vec::new();
    {
        let e = png::Encoder::new(&mut b, 1, 1);
        e.write_header().unwrap().write_image_data(&[110]).unwrap();
    }
    b
}
#[test]
fn exact_schema_and_media_only() {
    let (_t, _p, a, mut db) = fixture();
    for v in [json!(null), json!(2), json!(33), json!("1")] {
        let mut p = create();
        p["style"] = v;
        if p["style"] == 2 {
            p["png"] = "../user/photo.png".into()
        }
        assert!(a.request(&mut db, &p, 1000).is_err())
    }
    for name in ["files", "tool", "outputPath", "model"] {
        let mut p = create();
        p[name] = "/other".into();
        assert!(a.request(&mut db, &p, 1000).is_err())
    }
    let mut bad = pixel();
    let n = bad.len();
    bad[n - 18] ^= 0x55;
    assert!(!png(&bad, 1024));
    let mut p = create();
    p["png"] = STANDARD.encode(bad).into();
    assert!(a.request(&mut db, &p, 1000).is_err());
    assert!(png(&pixel(), 1024));
}
#[test]
fn duplicate_conflict_and_recover_after_admission() {
    let (_t, root, a, mut db) = fixture();
    let p = create();
    assert_eq!(a.request(&mut db, &p, 1000).unwrap().0, 202);
    let mut different = p.clone();
    different["prompt"] = "Something different".into();
    assert!(matches!(
        a.request(&mut db, &different, 1001),
        Err(WorkerError::Reject(409, _))
    ));
    db.execute("UPDATE style_workshop_jobs SET response=NULL", [])
        .unwrap();
    let restarted = Art::new(&root);
    assert_eq!(restarted.request(&mut db, &p, 1002).unwrap().0, 202);
    assert_eq!(restarted.request(&mut db, &p, 1003).unwrap().0, 200);
    assert_eq!(
        db.query_row("SELECT count(*) FROM api_responses", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        restarted
            .request(&mut db, &json!({"action":"status","key":KEY}), 1004)
            .unwrap()
            .1["status"],
        "working"
    );
    restarted.reap(&db, 1005 + TTL).unwrap();
    assert!(matches!(
        restarted.request(&mut db, &json!({"action":"result","key":KEY}), 1005 + TTL),
        Err(WorkerError::Reject(404, _))
    ));
    assert!(fs::read_dir(root.join("style-workshop"))
        .unwrap()
        .next()
        .is_none());
}
#[test]
fn result_and_reference_must_be_real_bounded_images_in_own_directory() {
    let (_t, root, _a, _db) = fixture();
    let file = root.join("img.png");
    fs::write(&file, pixel()).unwrap();
    assert!(load(&file, MAX_RESULT).is_ok());
    let link = root.join("linked.png");
    symlink(&file, &link).unwrap();
    assert!(load(&link, MAX_RESULT).is_err());
    fs::hard_link(&file, root.join("hard.png")).unwrap();
    assert!(load(&file, MAX_RESULT).is_err());
    let more = vec![0; 90];
    assert!(!png(&more, 2048));
    let mut h = pixel();
    h[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(!png(&h, 2048));
}
