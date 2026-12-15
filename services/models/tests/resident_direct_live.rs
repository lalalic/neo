//! Opt-in actual resident Codex + actual isolated Relay daemon, never production.
use neo_models::{
    local_codex::{CodexThreadRunner, ThreadRunner},
    orchestrator::parse_envelope,
};
use std::path::PathBuf;
#[test]
#[ignore = "requires local authenticated Codex and explicitly launched disposable Relay daemon"]
fn resident_creates_real_isolated_draft_job() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let root = PathBuf::from(std::env::var("NEO_DIRECT_TEST_ROOT").expect("isolated test root"));
    assert!(
        root.starts_with(home.join("Workspace/.tmp")) && root.join("fixture-project/.git").is_dir()
    );
    let port = std::env::var("NEO_DIRECT_TEST_PORT")
        .expect("isolated test port")
        .parse::<u16>()
        .unwrap();
    assert!(port >= 18000 && port != 8787);
    let status: serde_json::Value = ureq::get(&format!("http://127.0.0.1:{port}/api/status"))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert_eq!(status["productionReady"], false);
    let cwd = root.join("agent-work");
    std::fs::create_dir_all(&cwd).unwrap();
    let runner = CodexThreadRunner::new(home.join(".local/bin/codex"), cwd).unwrap();
    let repo = root.join("fixture-project");
    let prompt=format!("Input channel: neo_mobile\nRequest ID (correlation only): direct_test_1215\nUser message:\nCreate one DRAFT-only Job on the explicitly isolated disposable native Relay daemon, using --port {port} on every job create, show or list command (review run has no --port option). Never use production port 8787 for Job operations. Canonical Git root: {} (fixture-project). Objective: read README and report its exact title, no project modifications. Acceptance: report exact title and confirm unchanged files. Title: Direct Orchestrator isolated acceptance 1215. Follow the actual independent preflight workflow, create only (no initial plan or execution), then job show on the same isolated port. Return verified Job ID. Do not repeat an uncertain create.",repo.display());
    // Explicit continuation of an earlier isolated test turn is allowed only
    // after authoritative confirmation that its isolated store is empty.
    let resume = std::env::var("NEO_DIRECT_TEST_RESUME").ok();
    let prompt = if resume.is_some() {
        assert_eq!(status["jobCount"], 0);
        format!("{prompt}\nThis is a new authorized attempt after the earlier reviewer stopped without creating any Job. Reuse the prior Objective file, verify the isolated inventory is empty, and run fresh independent preflight. Explicitly instruct both reviewers to read the actual Objective before deciding and not return an interim progress message. Do not bypass BLOCKED.")
    } else {
        prompt
    };
    // Independently exercise the creation/readback boundary with an exact
    // already reviewed Objective. This is not the fresh preflight E2E case.
    let prompt = if std::env::var_os("NEO_DIRECT_TEST_APPROVED_OBJECTIVE").is_some() {
        assert_eq!(status["jobCount"], 0);
        let objective = root.join("agent-work/direct_test_1215-objective.md");
        let receipt = root.join("approved-objective-review.json");
        let proof: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&receipt).unwrap()).unwrap();
        assert_eq!(proof["verdict"], "PASS");
        assert_eq!(proof["reviews"].as_array().unwrap().len(), 2);
        assert!(proof["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["verdict"] == "PASS"));
        format!("Input channel: neo_mobile\nRequest ID (correlation only): direct_create_receipt_test\nUser message:\nFor this separate isolated creation/readback test, use only the already independently preflighted unchanged Objective {} and actual dual-review PASS receipt {}. Read both files and verify the approved objective and scope. This is not the different objective that received BLOCKED. Create one DRAFT-only Job using that exact approved objective on disposable Relay port {port}; never use production port 8787. Do not start planning or execution. Verify inventory empty before create, then directly invoke agents-relay job create with --port {port} --preflight=true and the existing approved objective; independently read back with agents-relay job show --id ID --port {port} with unfiltered JSON. Return the verified Job ID. Do not re-review a different objective or modify the approved file. If proof is missing or invalid, stop.",objective.display(),receipt.display())
    } else {
        prompt
    };
    let reply = runner
        .run(&prompt, resume.as_deref(), &[], &mut |id| {
            println!("TEST_THREAD={id}");
            Ok(())
        })
        .unwrap();
    println!("DIRECT_REPLY={reply}");
    let envelope = parse_envelope(&reply).unwrap();
    let id = envelope["message"]["jobId"]
        .as_str()
        .expect("verified Job ID missing");
    let job: serde_json::Value = ureq::get(&format!("http://127.0.0.1:{port}/api/job?id={id}"))
        .call()
        .unwrap()
        .body_mut()
        .read_json()
        .unwrap();
    assert_eq!(job["id"], id);
    assert_eq!(job["repository"], "fixture-project");
    assert_eq!(job["projectRoot"], repo.to_string_lossy().as_ref());
    assert_eq!(job["state"], "DRAFT");
    assert!(job["tasks"].as_array().is_none_or(|v| v.is_empty()));
    assert!(job["plans"].as_array().is_none_or(|v| v.is_empty()));
    std::fs::write(
        root.join("direct-e2e-job.json"),
        serde_json::to_vec_pretty(&job).unwrap(),
    )
    .unwrap();
    println!("PASS real isolated Job creation: {id}");
}
