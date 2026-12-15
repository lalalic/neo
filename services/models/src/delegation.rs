//! Authenticated Neo Orchestrator -> existing WebHelm/Relay delivery adapters.
//! Native Codex proposes a bounded route, but cannot execute commands itself.
//! A verified receipt is mandatory before reporting that a mission started.
use crate::Result;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    process::Command,
};

const MAX_OBJECTIVE: usize = 16_000;

pub fn validate_control(value: &Value) -> Result<()> {
    let Some(obj) = value.as_object() else {
        return Err("invalid Orchestrator delegation proposal".into());
    };
    if obj.len() != 4
        || obj.get("type").and_then(Value::as_str) != Some("delegate")
        || obj
            .keys()
            .any(|key| !["type", "route", "repository", "objective"].contains(&key.as_str()))
        || !obj.contains_key("repository")
        || !obj.contains_key("objective")
    {
        return Err("unknown Orchestrator control operation".into());
    }
    let route = obj["route"].as_str().ok_or("missing delegation route")?;
    let repo = &obj["repository"];
    let objective = &obj["objective"];
    match route {
        "webhelm_research" | "webhelm_hotfix" if repo.is_null() && objective.is_null() => {}
        "relay_development" | "relay_mission"
            if repo.as_str().is_some_and(allowed_repo_name)
                && objective
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= MAX_OBJECTIVE) => {}
        _ => return Err("invalid delegation route, repository or objective".into()),
    }
    Ok(())
}

pub(crate) fn allowed_repo_name(v: &str) -> bool {
    v.len() >= 2
        && v.len() <= 55
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !v.starts_with('-')
        && !v.ends_with('-')
}

/// The resident Sol Orchestrator selects the mission route from ordinary
/// natural language, on BOTH Mobile and Sprite. This is a separate narrow
/// owner-action gate, not a routing classifier: never infer authorization
/// from a model's proposed `control` alone. Explicit legacy slash commands
/// still work, and must never be silently reinterpreted as another route.
pub fn explicitly_requested(raw: &str, route: &str) -> bool {
    let lower = raw.trim().to_lowercase();
    if lower.is_empty() || lower.len() > MAX_OBJECTIVE {
        return false;
    }
    let command = match route {
        "webhelm_research" => "/research ",
        "webhelm_hotfix" => "/hotfix ",
        "relay_development" => "/dev ",
        "relay_mission" => "/job ",
        _ => return false,
    };
    if lower.starts_with('/') {
        return lower.starts_with(command);
    }

    // A request for an explanation is conversation, even if it mentions
    // developer tasks. Context-free questions are not write authorization.
    if [
        "为什么",
        "怎么",
        "如何",
        "是否",
        "能不能",
        "是不是",
        "what ",
        "why ",
        "how ",
        "is ",
        "does ",
        "should ",
        "could i ",
        "do i ",
        "tell me ",
    ]
    .iter()
    .any(|head| lower.starts_with(head))
    {
        return false;
    }
    // Guard the common Chinese noun/definition question "研究工具是什么？".
    if ["是什么", "什么意思", "有什么用", "指什么"]
        .iter()
        .any(|tail| lower.contains(tail))
        && !["请", "帮我", "替我", "把", "给我", "please "]
            .iter()
            .any(|head| lower.starts_with(head))
    {
        return false;
    }

    // Strong natural-language imperatives establish owner intent regardless
    // of task category; the *model* (not lexical substring matching) chooses
    // Chat vs WebHelm Research/Hotfix vs Relay Development.
    const IMPERATIVE: &[&str] = &[
        "请",
        "帮我",
        "给我",
        "替我",
        "现在",
        "开始",
        "执行",
        "继续",
        "马上",
        "把",
        "将",
        "让",
        "修",
        "修好",
        "改",
        "改进",
        "更新",
        "升级",
        "新增",
        "添加",
        "删除",
        "移除",
        "优化",
        "实现",
        "开发",
        "设计",
        "制作",
        "测试",
        "部署",
        "安装",
        "清理",
        "研究",
        "调研",
        "调查",
        "分析",
        "比较",
        "查找",
        "找",
        "搜索",
        "搜",
        "评估",
        "检查",
        "排查",
        "整理",
        "构建",
        "创建",
        "建立",
        "安排",
        "做",
        "hotfix ",
        "fix ",
        "research ",
        "investigate ",
        "build ",
        "implement ",
        "develop ",
        "create ",
        "make ",
        "change ",
        "update ",
        "upgrade ",
        "add ",
        "remove ",
        "delete ",
        "test ",
        "check ",
        "review ",
        "evaluate ",
        "analyze ",
        "compare ",
        "find ",
        "search ",
        "design ",
        "deploy ",
        "install ",
        "start ",
        "continue ",
        "please ",
        "let's ",
        "can you ",
        "could you ",
        "yes, start ",
        "yes, create ",
        "yes, hotfix",
        "ok, start ",
        "ok, create ",
        "好，开始",
        "好，创建",
        "确认创建",
    ];
    IMPERATIVE.iter().any(|head| lower.starts_with(head))
}

pub trait Delegator: Send + Sync {
    fn dispatch(&self, request_id: &str, user_text: &str, control: &Value) -> Result<Receipt>;
}

#[derive(Clone, Debug)]
pub struct Receipt {
    pub text: String,
    pub job_id: Option<String>,
}

pub struct NativeDelegator {
    home: PathBuf,
    data: PathBuf,
}
impl NativeDelegator {
    pub fn new(home: PathBuf, data: PathBuf) -> Result<Self> {
        if !home.is_absolute() || !data.is_absolute() {
            return Err("delegation roots must be absolute".into());
        }
        fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        Ok(Self { home, data })
    }
    fn local_bin(&self, name: &str) -> Result<PathBuf> {
        let path = self.home.join(".local/bin").join(name);
        if !path.is_file() {
            return Err(format!("{name} CLI is not installed"));
        }
        Ok(path)
    }
    fn relay_bin(&self) -> Result<PathBuf> {
        let local = self.home.join(".local/bin/agents-relay");
        if local.is_file() {
            return Ok(local);
        }
        let brew = PathBuf::from("/opt/homebrew/bin/agents-relay");
        if brew.is_file() {
            return Ok(brew);
        }
        Err("Agents Relay CLI unavailable".into())
    }
    fn save_private(&self, filename: &str, bytes: &[u8]) -> Result<PathBuf> {
        if bytes.len() > 45_000 {
            return Err("delegation input too large".into());
        }
        let path = self.data.join(filename);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| "delegation input already exists; no duplicate write".to_owned())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }
    fn cli(cmd: &mut Command, label: &str) -> Result<Value> {
        let output = cmd
            .output()
            .map_err(|e| format!("{label} invocation unavailable: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "{label} rejected submission; inspect its native receipt"
            ));
        }
        if output.stdout.len() > 1_000_000 {
            return Err("CLI receipt too large".into());
        }
        serde_json::from_slice::<Value>(&output.stdout)
            .map_err(|_| format!("{label} returned no structured receipt"))
    }
    fn webhelm(&self, id: &str, input: &str, route: &str) -> Result<Receipt> {
        let instruction = if route == "webhelm_hotfix" {
            "Autonomous hotfix: investigate, implement, independently review, fix, test end-to-end, merge and report live evidence. Do not create an Agents Relay job unless explicitly needed by the worker."
        } else {
            "Research the request with sources and deliver evidence-backed findings. No repository or external service writes without separate authorization."
        };
        let body = json!({"message":format!("Neo Orchestrator delegated mission {id}.\n\nExecution policy: {instruction}\n\nExact user request (source of truth):\n{input}\n\nWhen done, report verified outcomes, not guesses."),
                          "thinking_level":"high"});
        let path = self.save_private(&format!("{id}.webhelm.json"), body.to_string().as_bytes())?;
        let bin = self.local_bin("webhelm")?;
        let output = Self::cli(
            Command::new(bin)
                .args([
                    "platform",
                    "run",
                    "chatgpt",
                    "new-thread",
                    "--auto-session",
                    "--timeout-ms",
                    "150000",
                    "--config",
                ])
                .arg(&path),
            "WebHelm ChatGPT",
        )?;
        let status = output["status"].as_str().unwrap_or("");
        let thread = output["thread_id"].as_str().unwrap_or("");
        let url = output["thread_url"].as_str().unwrap_or("");
        // Official new-thread's verified receipt always includes a durable
        // UUID and canonical /c/<uuid> URL. Status alone is not proof of Send.
        let verified = status == "submitted"
            && valid_chatgpt_thread_id(thread)
            && valid_chatgpt_url(url)
            && url::Url::parse(url)
                .ok()
                .is_some_and(|u| u.path().ends_with(&format!("/c/{thread}")));
        let queued = matches!(status, "queued" | "accepted")
            && (output["queue_id"].is_string() || output["queued_id"].is_string());
        if !verified && !queued {
            return Err("WebHelm did not provide a verified submission/queue receipt".into());
        }
        let kind = if route == "webhelm_hotfix" {
            "Hotfix"
        } else {
            "Research"
        };
        let suffix = if valid_chatgpt_url(url) {
            format!("\n{url}")
        } else {
            "".into()
        };
        Ok(Receipt {
            text: format!("{kind} 已提交到 WebHelm ChatGPT，执行尚未完成。{suffix}"),
            job_id: None,
        })
    }
    fn repo(&self, name: &str) -> Result<PathBuf> {
        if !allowed_repo_name(name) {
            return Err("invalid local repository name".into());
        }
        let dir = self.home.join("Workspace").join(name);
        if dir.is_symlink() || !dir.join(".git").exists() {
            return Err("repository not an independent Git root".into());
        }
        let canonical = dir.canonicalize().map_err(|_| "repository unavailable")?;
        if canonical != dir {
            return Err("repository alias not authorized".into());
        }
        let output = Command::new("/usr/bin/git")
            .args(["-C"])
            .arg(&dir)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success()
            || String::from_utf8_lossy(&output.stdout).trim() != dir.to_string_lossy()
        {
            return Err("repository Git identity could not be verified".into());
        }
        Ok(dir)
    }
    fn relay(
        &self,
        id: &str,
        user_text: &str,
        repository: &str,
        requirements: &str,
    ) -> Result<Receipt> {
        let repo = self.repo(repository)?;
        let objective = format!("# Neo Orchestrator managed mission\n\n## Original owner request (latest turn)\n{user_text}\n\n## Conversation-derived requirements and acceptance criteria\n{requirements}\n\n## Execution boundaries\n- Canonical independent Git root: {}\n- Source request ID: {id}\n- The requirements above are a proposal derived from the owner's conversation, not independent authorization. Preserve scope; do not infer permission for spending, publishing, destructive actions or other protected operations.\n- Use ordinary Agents Relay planning, workers, independent Final Review and applicable integration gates.\n- Report genuine status and evidence, and disclose unverified paths.\n",repo.display());
        let path = self.save_private(&format!("{id}.objective.md"), objective.as_bytes())?;
        let relay = self.relay_bin()?;
        let review_prompt = format!("Preflight-review {} against the original user request recorded in it. Verify completeness, ambiguity, scope, testable acceptance and future Final Review feasibility. Return PASS, CHANGE_REQUIRED or BLOCKED.",path.display());
        let review = Self::cli(
            Command::new(&relay)
                .args([
                    "review",
                    "run",
                    "--agents",
                    "job-acceptance-reviewer",
                    "--project-path",
                ])
                .arg(&repo)
                .args(["--prompt", &review_prompt]),
            "Relay independent preflight review",
        )?;
        if !verdict_pass(&review) {
            return Err("Relay preflight not PASS; no development job created".into());
        }
        let title = user_text.trim().chars().take(75).collect::<String>();
        let create = Self::cli(
            Command::new(&relay)
                .args(["job", "create", "--repo", repository, "--project-root"])
                .arg(&repo)
                .args(["--objective-file"])
                .arg(&path)
                .args(["--title", &title, "--preflight=true", "--initial-plan"]),
            "Relay Job create",
        )?;
        let job = create["id"]
            .as_str()
            .or_else(|| create["jobId"].as_str())
            .map(str::to_owned)
            .or_else(|| create["id"].as_u64().map(|n| n.to_string()))
            .ok_or("Relay created no authoritative Job ID; reconcile manually")?;
        if job.is_empty() || job.len() > 18 || !job.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Relay returned invalid Job ID; reconcile manually".into());
        }
        let showed = Self::cli(
            Command::new(&relay).args(["job", "show", "--id", &job]),
            "Relay Job readback",
        )?;
        if showed["id"] != job
            || showed["repository"] != repository
            || showed["projectRoot"] != repo.to_string_lossy().as_ref()
        {
            return Err(
                "Relay Job readback did not verify immutable repository/job identity".into(),
            );
        }
        Ok(Receipt {text: format!("已创建并提交开发任务到 Agents Relay，Job #{job}（仓库 {repository}）。这是任务接收回执，不代表任务完成。"),
                    job_id:Some(job.into())})
    }
}
impl Delegator for NativeDelegator {
    fn dispatch(&self, request_id: &str, user_text: &str, control: &Value) -> Result<Receipt> {
        validate_control(control)?;
        if request_id.len() > 128
            || !request_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("invalid delegation request identity".into());
        }
        if user_text.is_empty() || user_text.len() > MAX_OBJECTIVE {
            return Err("invalid delegation objective".into());
        }
        let route = control["route"].as_str().ok_or("missing route")?;
        if !explicitly_requested(user_text, route) {
            return Err(
                "No explicit action request found. Ask before submitting a mission.".into(),
            );
        }
        match route {
            "webhelm_research" | "webhelm_hotfix" => self.webhelm(request_id, user_text, route),
            "relay_development" | "relay_mission" => {
                let repo = control["repository"]
                    .as_str()
                    .ok_or("Specify the exact repository for development")?;
                self.relay(
                    request_id,
                    user_text,
                    repo,
                    control["objective"]
                        .as_str()
                        .ok_or("Missing confirmed mission requirements")?,
                )
            }
            _ => Err("invalid route".into()),
        }
    }
}
fn verdict_pass(value: &Value) -> bool {
    if let Some(obj) = value.as_object() {
        if ["verdict", "status"]
            .iter()
            .any(|k| obj.get(*k).and_then(Value::as_str) == Some("PASS"))
        {
            return true;
        }
        return ["review", "result", "outcome"]
            .iter()
            .any(|k| value.get(*k).is_some_and(verdict_pass));
    }
    false
}
fn valid_chatgpt_thread_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn valid_chatgpt_url(input: &str) -> bool {
    url::Url::parse(input).ok().is_some_and(|url| {
        url.scheme() == "https"
            && matches!(url.host_str(), Some("chatgpt.com" | "chat.openai.com"))
            && url.path().len() > 8
            && url.username().is_empty()
            && url.password().is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_allowlisted_routes_and_explicit_owner_commands() {
        assert!(validate_control(
            &json!({"type":"delegate","route":"webhelm_research","repository":null,"objective":null})
        )
        .is_ok());
        assert!(validate_control(
            &json!({"type":"delegate","route":"relay_development","repository":"neox","objective":"Implement reliable chat; verify the user can send and receive."})
        )
        .is_ok());
        assert!(validate_control(&json!({"type":"delegate","route":"relay_mission","repository":"neox","objective":"Research and compare results; deliver a reviewed report."})).is_ok());
        assert!(validate_control(&json!({"type":"delegate","route":"relay_development","repository":null,"objective":"Implement feature."})).is_err());
        assert!(validate_control(&json!({"type":"delegate","route":"relay_development","repository":"neox","objective":" "})).is_err());
        for v in [
            json!({"type":"delete","route":"relay_development","repository":"neox","objective":"Implement reliable chat; verify the user can send and receive."}),
            json!({"type":"delegate","route":"relay_development","repository":"../neox"}),
            json!({"type":"delegate","route":"webhelm_research","repository":"neox"}),
            json!({"type":"delegate","route":"relay_development","repository":"neox","shell":"rm -rf /"}),
        ] {
            assert!(validate_control(&v).is_err());
        }
        assert!(explicitly_requested(
            "/research 比较模型",
            "webhelm_research"
        ));
        assert!(explicitly_requested("请修复桌面精灵", "webhelm_hotfix"));
        assert!(explicitly_requested("把登录 bug 修好", "webhelm_hotfix"));
        assert!(explicitly_requested(
            "研究 WebMCP 浏览器 API",
            "webhelm_research"
        ));
        assert!(explicitly_requested(
            "比较 Claude 和 GPT 的 API",
            "webhelm_research"
        ));
        assert!(explicitly_requested(
            "新增 Sprite MCP 工具",
            "relay_development"
        ));
        assert!(explicitly_requested(
            "让 Neo Mobile 支持后台通知",
            "relay_development"
        ));
        assert!(explicitly_requested("hotfix it", "webhelm_hotfix"));
        assert!(explicitly_requested(
            "update the connector for native chat",
            "relay_development"
        ));
        assert!(explicitly_requested(
            "can you research open MCP?",
            "webhelm_research"
        ));
        // A model-selected route need not match literal keywords in the text.
        assert!(explicitly_requested(
            "把 Chrome 的页面修复好",
            "relay_development"
        ));
        assert!(explicitly_requested(
            "请开发 Neo Mobile 新版",
            "relay_development"
        ));
        assert!(!explicitly_requested("/dev 开发", "webhelm_research"));
        assert!(!explicitly_requested(
            "研究工具是什么意思？",
            "webhelm_research"
        ));
        assert!(!explicitly_requested("what is a hotfix", "webhelm_hotfix"));
        assert!(!explicitly_requested(
            "为什么 Agent 要创建 job？",
            "relay_development"
        ));
        assert!(!explicitly_requested(
            "如何修复这个 bug？",
            "webhelm_hotfix"
        ));
        assert!(!explicitly_requested(
            "Neo 好像可以自动创建 job",
            "relay_development"
        ));
        assert!(!explicitly_requested("", "webhelm_research"));
        assert!(!explicitly_requested("yes", "relay_mission"));
        assert!(explicitly_requested("yes, create the job", "relay_mission"));
        assert!(explicitly_requested(
            "/job research and deliver",
            "relay_mission"
        ));
    }
    fn script(path: &std::path::Path, source: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, source).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    #[test]
    fn webhelm_cli_receipt_contains_verified_real_thread_not_fake_job_id() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().canonicalize().unwrap();
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        script(&bin.join("webhelm"), "#!/bin/sh\n[ \"$1\" = platform ] || exit 7\n[ \"$4\" = new-thread ] || exit 7\necho '{\"status\":\"submitted\",\"thread_id\":\"01234567-89ab-4cde-8123-0123456789ab\",\"thread_url\":\"https://chatgpt.com/c/01234567-89ab-4cde-8123-0123456789ab\"}'\n");
        let directory = home.join("state");
        let d = NativeDelegator::new(home.clone(), directory.clone()).unwrap();
        let request = json!({"type":"delegate","route":"webhelm_research","repository":null,"objective":null});
        let receipt = d
            .dispatch("test_request1", "/research 比较模型架构", &request)
            .unwrap();
        assert!(receipt.text.contains("https://chatgpt.com/c/"));
        assert!(receipt.job_id.is_none());
        let cfg: Value = serde_json::from_slice(
            &fs::read(directory.join("test_request1.webhelm.json")).unwrap(),
        )
        .unwrap();
        assert!(cfg["message"]
            .as_str()
            .unwrap()
            .contains("/research 比较模型架构"));
        assert!(cfg["message"].as_str().unwrap().contains("Research"));
        let deny = d.dispatch("test_request2", "what is research?", &request);
        assert!(deny.is_err());
        assert!(!directory.join("test_request2.webhelm.json").exists());
    }
    #[test]
    fn relay_only_creates_after_independent_pass_then_verifies_job_identity() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().canonicalize().unwrap();
        let repo = home.join("Workspace/neox");
        fs::create_dir_all(&repo).unwrap();
        let init = Command::new("/usr/bin/git")
            .args(["init", "-q"])
            .arg(&repo)
            .output()
            .unwrap();
        assert!(init.status.success());
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        let script_file = bin.join("agents-relay");
        script(&script_file,&format!("#!/bin/sh\ncase \"$1 $2\" in\n 'review run') echo '{{\"verdict\":\"PASS\"}}';;\n 'job create') case \" $* \" in *' --preflight=true '*) echo '{{\"id\":\"777\"}}';; *) exit 19;; esac;;\n 'job show') echo '{{\"id\":\"777\",\"repository\":\"neox\",\"projectRoot\":\"{}\"}}';;\n *) exit 14;; esac\n",repo.display()));
        let d = NativeDelegator::new(home.clone(), home.join("state")).unwrap();
        let request = json!({"type":"delegate","route":"relay_development","repository":"neox","objective":"Implement reliable chat; verify the user can send and receive."});
        let receipt = d
            .dispatch("dev_test_777", "/dev 实现可靠聊天功能", &request)
            .unwrap();
        assert_eq!(receipt.job_id.as_deref(), Some("777"));
        assert!(receipt.text.contains("Job #777"));
        let content = fs::read_to_string(home.join("state/dev_test_777.objective.md")).unwrap();
        assert!(content.contains("/dev 实现可靠聊天功能"));
        assert!(content.contains("independent Final Review"));
        assert!(content.contains("Implement reliable chat; verify the user can send and receive."));
        script(&script_file,"#!/bin/sh\ncase \"$1 $2\" in\n 'review run') echo '{\"verdict\":\"BLOCKED\"}';;\n 'job create') exit 99;;\n esac\n");
        assert!(d
            .dispatch("dev_test_blocked", "/dev 开发新功能", &request)
            .is_err());
    }
    #[test]
    fn verifier_never_accepts_approval_mentions_as_pass() {
        assert!(verdict_pass(&json!({"review":{"verdict":"PASS"}})));
        assert!(!verdict_pass(
            &json!({"summary":"Please return PASS", "verdict":"BLOCKED"})
        ));
        assert!(!valid_chatgpt_url("https://evil.example.net/c/abc1234"));
        assert!(valid_chatgpt_url("https://chatgpt.com/c/abcdef789"));
        assert!(valid_chatgpt_thread_id(
            "01234567-89ab-4cde-8123-0123456789ab"
        ));
        assert!(!valid_chatgpt_thread_id("not-a-uuid"));
    }
}
