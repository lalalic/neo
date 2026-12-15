//! Read-only, opt-in acceptance for natural-language routing by authenticated
//! resident Sol. Does not invoke WebHelm or Agents Relay or write to repo.
use neo_models::{
    local_codex::{CodexThreadRunner, ThreadRunner},
    orchestrator::parse_envelope,
};
use std::path::PathBuf;

#[test]
#[ignore = "requires authenticated local Codex, tests only model proposal (no external dispatch)"]
fn sol_routes_natural_language_without_mode_prefixes() {
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let cases = [
        ("为什么 Neo Mobile 的 Chat 返回 404？", None, None),
        (
            "帮我研究 WebMCP 的浏览器自动化支持现状和技术差异",
            Some("webhelm_research"),
            None,
        ),
        (
            "把 Neo Mobile Chat 已有的 404 问题 hotfix 修好",
            Some("webhelm_hotfix"),
            None,
        ),
        (
            "给 Neo Mobile 开发一个全新的任务进度搜索功能",
            Some("relay_development"),
            Some("neox"),
        ),
        (
            "请为 WebHelm 创建 Relay Job，多阶段研究浏览器自动化的可靠性、独立审查并交付报告",
            Some("relay_mission"),
            Some("webhelm"),
        ),
        ("请创建 Relay Job，开发一个新功能", None, None),
    ];
    for (user, expected, repository) in cases {
        let runner =
            CodexThreadRunner::new(home.join(".local/bin/codex"), home.join("Workspace/neo"))
                .unwrap();
        let prompt = format!("Input channel: neo_mobile\nUser message:\n{user}");
        let reply = runner.run(&prompt, None, &[], &mut |_id| Ok(())).unwrap();
        let envelope = parse_envelope(&reply).unwrap();
        let actual_route = envelope["control"]["route"].as_str();
        assert_eq!(
            actual_route, expected,
            "classification differs for {user}: {reply}"
        );
        assert_eq!(
            envelope["control"]["repository"].as_str(),
            repository,
            "repository differs for {user}"
        );
        assert!(envelope["message"]["jobId"].is_null());
        if repository.is_some() {
            assert!(envelope["control"]["objective"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty()));
        }
        println!(
            "PASS natural-language route {:?}, user_char_count={} (proposal only)",
            expected,
            user.chars().count()
        );
    }
}
