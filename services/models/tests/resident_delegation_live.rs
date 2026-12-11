//! Opt-in native Codex schema/route acceptance, no external delegation effect.
use neo_models::{
    local_codex::{CodexThreadRunner, ThreadRunner},
    orchestrator::parse_envelope,
};
use std::path::PathBuf;

#[test]
#[ignore = "authenticated Sol app-server required; dry-run structured proposals only"]
fn sol_can_propose_research_without_publishing_or_executing_jobs() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let runner =
        CodexThreadRunner::new(home.join(".local/bin/codex"), home.join("Workspace/neo")).unwrap();
    let mut id = None;
    let prompt="Input channel: neo_mobile\nUser message:\n/research 请研究 Swift Concurrency 中 actor 的基本语义，整理资料。不做任何外部写入。";
    let response = runner
        .run(prompt, None, &[], &mut |thread| {
            id = Some(thread.to_owned());
            Ok(())
        })
        .unwrap();
    let envelope = parse_envelope(&response).unwrap();
    assert_eq!(
        envelope["control"]["type"], "delegate",
        "resident model must propose a bounded native delegation"
    );
    assert_eq!(envelope["control"]["route"], "webhelm_research");
    assert_eq!(envelope["control"]["repository"], serde_json::Value::Null);
    assert!(envelope["message"]["jobId"].is_null());
    assert!(id.is_some());
    println!(
        "RESEARCH_CONTROL_PROPOSED_NO_EXTERNAL_EFFECT={}",
        envelope["control"]
    );
}
