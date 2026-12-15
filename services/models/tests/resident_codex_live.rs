//! Opt-in real Codex app-server acceptance: exercises first turn, resident reuse,
//! and separate-instance resume without any production Orchestrator state.
use neo_models::{
    local_codex::{CodexThreadRunner, ThreadRunner},
    orchestrator::parse_envelope,
};
use std::{path::PathBuf, sync::Mutex};

#[test]
#[ignore = "requires authenticated local Codex and a verified model; run explicitly"]
fn resident_local_codex_keeps_one_thread_and_uses_the_spoken_reply_contract() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let tmp = tempfile::Builder::new()
        .prefix("resident-continuity-")
        .tempdir_in(home.join("Workspace/.tmp"))
        .unwrap();
    let cwd = tmp.path().to_path_buf();
    let runner = CodexThreadRunner::new(home.join(".local/bin/codex"), cwd.clone()).unwrap();
    // Prewarm without user input must NOT create/persist a ghost thread.
    runner
        .warm(None, &mut |_| panic!("empty prewarm persisted a thread"))
        .unwrap();
    drop(runner);
    let runner = CodexThreadRunner::new(home.join(".local/bin/codex"), cwd.clone()).unwrap();
    runner
        .warm(None, &mut |_| panic!("restart prewarm persisted a thread"))
        .unwrap();
    let binding = Mutex::new(None::<String>);
    let prompt1 =
        "Input channel: sprite\nUser message:\n请回答 13 + 29 是多少，直接说数字，不调用工具。";
    let answer = runner
        .run(prompt1, None, &[], &mut |received| {
            *binding.lock().unwrap() = Some(received.to_owned());
            Ok(())
        })
        .unwrap();
    let id = binding
        .lock()
        .unwrap()
        .clone()
        .expect("first real turn must bind persistent Codex thread");
    println!("FIRST_REAL_TURN_THREAD={id}");
    let result = parse_envelope(&answer).expect("role's JSON response contract must hold");
    println!(
        "SPRITE_ANSWER={}",
        result["message"]["text"].as_str().unwrap_or("")
    );
    assert!(result["message"]["text"].as_str().unwrap().contains("42"));
    let answer2 = runner
        .run(
            "Input channel: neo_mobile\nUser message:\n上一个数字是多少？不要调用工具。",
            Some(&id),
            &[],
            &mut |received| {
                assert_eq!(received, id);
                Ok(())
            },
        )
        .unwrap();
    let result2 = parse_envelope(&answer2).expect("mobile role must share the same contract");
    println!(
        "MOBILE_ANSWER={}",
        result2["message"]["text"].as_str().unwrap_or("")
    );
    assert!(result2["message"]["text"].as_str().unwrap().contains("42"));
    drop(runner);
    let resumed = CodexThreadRunner::new(home.join(".local/bin/codex"), cwd).unwrap();
    resumed
        .warm(Some(&id), &mut |received| {
            assert_eq!(received, id);
            Ok(())
        })
        .unwrap();
    println!("RECONNECTED_THREAD={id}");
}
