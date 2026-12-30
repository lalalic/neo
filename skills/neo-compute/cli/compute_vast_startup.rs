//! Exact-lease Vast allocation, all-in pricing, and SSH readiness.
//! Startup may wait on a slow image; it never rents another instance or
//! extends the original watchdog deadline.
use super::{capture, rx, vast_instances_with_timeout};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    io::Read,
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub(crate) const VAST_RESERVE: f64 = 1.0;

#[derive(Clone, Copy)]
pub(crate) struct VastPriceLimit {
    max_hourly: f64,
    budget: f64,
    seconds: u64,
}
impl VastPriceLimit {
    pub(crate) fn new(max_hourly: f64, budget: f64, seconds: u64) -> Result<Self, String> {
        if !(max_hourly.is_finite()
            && max_hourly > 0.0
            && budget.is_finite()
            && budget > 0.0
            && seconds > 0)
        {
            return Err("Invalid Vast spending ceiling".into());
        }
        Ok(Self {
            max_hourly,
            budget,
            seconds,
        })
    }
    pub(crate) fn verify(self, rate: f64) -> Result<(), String> {
        if !(rate.is_finite() && rate > 0.0) {
            return Err("Vast all-in hourly rate unavailable".into());
        }
        if rate > self.max_hourly + 1e-9 {
            return Err(format!(
                "Vast actual all-in rate ${rate:.4}/h exceeds approved hourly limit ${:.4}/h",
                self.max_hourly
            ));
        }
        if rate * self.seconds as f64 / 3600.0 + VAST_RESERVE > self.budget + 1e-9 {
            return Err(format!("Vast actual all-in rate ${rate:.4}/h exceeds approved total budget with cleanup reserve ${:.4}", self.budget));
        }
        Ok(())
    }
}

pub(crate) fn lease_deadline(epoch_ms: i64) -> Instant {
    let remaining = epoch_ms.saturating_sub(chrono::Utc::now().timestamp_millis());
    Instant::now() + Duration::from_millis(remaining.max(0) as u64)
}

pub(crate) fn batch_readiness_deadline(deadline: Instant, seconds: u64) -> Instant {
    // Allocation, provider image pull, SSH and service startup share a
    // bounded portion of the original lease. No time reset on SSH attempts.
    // Preserve at least 120s or a third of the runtime for actual work.
    let reserve = (seconds / 3).max(120).min(seconds);
    let startup = seconds.saturating_sub(reserve).min(900);
    deadline - Duration::from_secs(seconds - startup)
}

fn remaining(until: Instant, limit: Duration) -> Option<Duration> {
    let left = until.saturating_duration_since(Instant::now());
    (!left.is_zero()).then_some(left.min(limit))
}

fn pause(until: Instant, interval: Duration) {
    thread::sleep(
        until
            .saturating_duration_since(Instant::now())
            .min(interval),
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Loading,
    Running,
    Terminal,
    Unknown,
}
impl Stage {
    fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("").to_ascii_lowercase().as_str() {
            "running" | "ready" => Self::Running,
            "loading" | "created" | "creating" | "starting" | "queued" | "pending"
            | "connecting" | "initializing" | "restarting" => Self::Loading,
            "exited" | "stopped" | "failed" | "error" | "destroyed" | "dead" | "terminated" => {
                Self::Terminal
            }
            _ => Self::Unknown,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Loading => "provider image/instance loading",
            Self::Running => "provider running",
            Self::Terminal => "provider instance terminated",
            Self::Unknown => "unrecognized provider startup status",
        }
    }
}

struct Observation {
    stage: Stage,
    rate: Option<f64>,
}

fn exact_observation(id: u64, timeout: Duration) -> Result<Observation, String> {
    let rows = vast_instances_with_timeout(timeout)
        .map_err(|_| "Vast provider status temporarily unavailable")?;
    let mut matching = rows.iter().filter(|row| row["id"].as_u64() == Some(id));
    let row = matching
        .next()
        .ok_or("Vast exact instance not yet reported")?;
    if matching.next().is_some() {
        return Err("Vast exact instance status ambiguous".into());
    }
    let rate = row["dph_total"]
        .as_f64()
        .or_else(|| row["dph_total"].as_str().and_then(|raw| raw.parse().ok()))
        .filter(|rate| rate.is_finite() && *rate > 0.0);
    Ok(Observation {
        stage: Stage::parse(row["actual_status"].as_str()),
        rate,
    })
}

/// Web can confirm the contract price before marking a paid session running.
/// A loading instance is still billable; its quote, if available, is checked
/// without waiting for the service itself to allocate.
pub(crate) fn verify_created_price(
    instance: u64,
    price: VastPriceLimit,
    until: Instant,
) -> Result<f64, String> {
    while let Some(timeout) = remaining(until, Duration::from_secs(15)) {
        if let Ok(observed) = exact_observation(instance, timeout) {
            if let Some(rate) = observed.rate {
                price.verify(rate)?;
                if observed.stage == Stage::Terminal {
                    return Err("Vast provider instance terminated before startup".into());
                }
                if Instant::now() < until {
                    return Ok(rate);
                }
            }
            if observed.stage == Stage::Terminal {
                return Err("Vast provider instance terminated before startup".into());
            }
        }
        pause(until, Duration::from_secs(3));
    }
    Err("Vast all-in hourly rate could not be verified before startup deadline".into())
}

fn ssh_url(instance: u64, timeout: Duration) -> Result<url::Url, String> {
    let text = capture("vastai", &["ssh-url", &instance.to_string()], None, timeout)
        .map_err(|_| "Vast SSH destination unavailable")?;
    let parsed = url::Url::parse(text.trim()).map_err(|_| "Invalid Vast SSH destination")?;
    if parsed.scheme() != "ssh"
        || !parsed
            .host_str()
            .is_some_and(|h| rx(r"^[A-Za-z0-9_.-]+$").is_match(h))
        || !parsed.port().is_some_and(|p| p > 0)
        || !(parsed.username().is_empty() || rx(r"^[A-Za-z0-9_.-]+$").is_match(parsed.username()))
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
    {
        return Err("Invalid Vast SSH destination".into());
    }
    Ok(parsed)
}

/// Static classifications only. SSH stderr can contain private hostnames,
/// paths or URLs; it stays in a small rolling buffer and is never output.
#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Diagnostic {
    #[default]
    None,
    Network,
    ServiceNotListening,
    ForwardDenied,
    Authentication,
    HostKey,
}
impl Diagnostic {
    fn classify(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
        if text.contains("host key verification failed")
            || text.contains("remote host identification has changed")
            || text.contains("offending") && text.contains("host key")
        {
            Self::HostKey
        } else if text.contains("permission denied (publickey")
            || text.contains("authentication failed")
            || text.contains("no supported authentication methods")
            || text.contains("bad permissions")
            || text.contains("unprotected private key file")
            || text.contains("load key") && text.contains("invalid format")
        {
            Self::Authentication
        } else if text.contains("administratively prohibited") {
            Self::ForwardDenied
        } else if text.contains("open failed: connect failed")
            || text.contains("channel ") && text.contains("connection refused")
        {
            Self::ServiceNotListening
        } else if text.contains("connection refused")
            || text.contains("connection timed out")
            || text.contains("operation timed out")
            || text.contains("no route to host")
            || text.contains("could not resolve hostname")
            || text.contains("connection reset")
            || text.contains("connection closed")
            || text.contains("address already in use")
            || text.contains("broken pipe")
            || text.contains("cannot listen")
        {
            Self::Network
        } else {
            Self::None
        }
    }
    fn permanent(self) -> bool {
        matches!(
            self,
            Self::HostKey | Self::Authentication | Self::ForwardDenied
        )
    }
    fn label(self) -> &'static str {
        match self {
            Self::None => "SSH exited or service health not ready",
            Self::Network => "SSH transport or loopback forwarding unavailable",
            Self::ServiceNotListening => "SSH tunnel alive, container service not listening",
            Self::ForwardDenied => "SSH server denied forwarding",
            Self::Authentication => "SSH authentication/key rejected",
            Self::HostKey => "SSH host identity verification rejected",
        }
    }
}

pub(crate) struct Tunnel {
    child: Child,
    pub(crate) port: u16,
    pub(crate) hourly_rate: f64,
    diagnostic: Arc<Mutex<Diagnostic>>,
}
impl Tunnel {
    pub(crate) fn alive(&mut self) -> Result<bool, String> {
        self.child
            .try_wait()
            .map(|status| status.is_none())
            .map_err(|_| "Cannot observe Vast SSH tunnel".into())
    }
    fn diagnostic(&self) -> Diagnostic {
        self.diagnostic
            .lock()
            .map(|v| *v)
            .unwrap_or(Diagnostic::None)
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGTERM);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The detached reader drains a bounded buffer and exits on EOF;
        // it never delays lease cleanup waiting for a subprocess pipe.
    }
}

fn open_tunnel(
    instance: u64,
    key: &Path,
    url: &url::Url,
    connect_limit: Duration,
    rate: f64,
) -> Result<Tunnel, String> {
    let reserved =
        TcpListener::bind("127.0.0.1:0").map_err(|_| "Cannot reserve loopback tunnel port")?;
    let local = reserved
        .local_addr()
        .map_err(|_| "Cannot read loopback tunnel port")?
        .port();
    drop(reserved);
    let host = url.host_str().ok_or("Missing Vast SSH hostname")?;
    let port = url.port().ok_or("Missing Vast SSH port")?;
    let user = if url.username().is_empty() {
        "root"
    } else {
        url.username()
    };
    let alias = format!("vast-{instance}");
    let mapping = format!("127.0.0.1:{local}:127.0.0.1:8000");
    let destination = format!("{user}@{host}");
    let connect_timeout = format!("ConnectTimeout={}", connect_limit.as_secs().clamp(1, 8));
    let mut command = Command::new("ssh");
    command.args(["-N", "-T", "-i"]).arg(key).args([
        "-p",
        &port.to_string(),
        "-o",
        "BatchMode=yes",
        "-o",
        "IdentitiesOnly=yes",
        "-o",
        &connect_timeout,
        "-o",
        "ExitOnForwardFailure=yes",
        "-o",
        "ServerAliveInterval=8",
        "-o",
        "ServerAliveCountMax=3",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        &format!("HostKeyAlias={alias}"),
        "-L",
        &mapping,
        &destination,
    ]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| "Cannot launch Vast SSH tunnel")?;
    let diagnostic = Arc::new(Mutex::new(Diagnostic::None));
    if let Some(mut stderr) = child.stderr.take() {
        let shared = diagnostic.clone();
        thread::spawn(move || {
            let mut chunk = [0u8; 2048];
            let mut window = Vec::with_capacity(8192);
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                window.extend_from_slice(&chunk[..n]);
                if window.len() > 8192 {
                    window.drain(..window.len() - 8192);
                }
                let observed = Diagnostic::classify(&window);
                if let Ok(mut state) = shared.lock() {
                    *state = (*state).max(observed);
                }
            }
        });
    }
    Ok(Tunnel {
        child,
        port: local,
        hourly_rate: rate,
        diagnostic,
    })
}

/// Wait for the actual allocated container, then keep one live SSH forward
/// through the health wait. Only a confirmed exited SSH child is replaced.
/// The caller supplies the original, bounded readiness deadline.
pub(crate) fn vast_tunnel(
    instance: u64,
    key: &Path,
    until: Instant,
    price: Option<VastPriceLimit>,
) -> Result<Tunnel, String> {
    if !key.is_file() {
        return Err("Vast SSH private key not found".into());
    }
    let mut tunnel: Option<Tunnel> = None;
    let mut last = "provider instance not yet allocated";
    let mut announced_loading = false;
    let mut announced_ssh = false;
    let mut next_provider_check = Instant::now();
    while let Some(timeout) = remaining(until, Duration::from_secs(15)) {
        if let Some(active) = tunnel.as_mut() {
            if !active.alive()? {
                // Give the bounded reader a chance to classify final stderr.
                pause(until, Duration::from_millis(50));
                let why = active.diagnostic();
                last = why.label();
                if why.permanent() {
                    return Err(format!(
                        "Vast startup failed: {last}; raw SSH diagnostics suppressed"
                    ));
                }
                tunnel = None;
                pause(until, Duration::from_secs(2));
                continue;
            }
            let why = active.diagnostic();
            if why.permanent() {
                return Err(format!(
                    "Vast startup failed: {}; raw SSH diagnostics suppressed",
                    why.label()
                ));
            }
            last = if why == Diagnostic::None {
                "SSH tunnel retained, waiting for container health"
            } else {
                why.label()
            };
            // A slow image may restart or terminate behind an already-open
            // SSH connection. Observe the exact rental periodically, without
            // tearing down the live forward merely because health is absent.
            if Instant::now() >= next_provider_check {
                next_provider_check = Instant::now() + Duration::from_secs(12);
                if let Some(check) = remaining(until, Duration::from_secs(5)) {
                    if let Ok(observed) = exact_observation(instance, check) {
                        if observed.stage == Stage::Terminal {
                            return Err("Vast provider instance terminated before startup".into());
                        }
                        if let Some(rate) = observed.rate {
                            if let Some(limit) = price {
                                limit.verify(rate)?;
                            }
                            active.hourly_rate = rate;
                        }
                        if observed.stage != Stage::Running {
                            last = observed.stage.label();
                        }
                    }
                }
            }
            let endpoint = crate::compute_transport::Endpoint::local(active.port)?;
            let health_timeout = remaining(until, Duration::from_secs(2));
            if health_timeout.is_some_and(|t| {
                endpoint
                    .json_get("/health", t)
                    .is_ok_and(|r| r["ok"] == true && r["service"] == "neo-gpu-v1")
            }) {
                // Recheck the exact actual contract/status before any input
                // transfer, not merely because an HTTP endpoint answered.
                if let Some(check_timeout) = remaining(until, Duration::from_secs(15)) {
                    if let Ok(observed) = exact_observation(instance, check_timeout) {
                        if observed.stage == Stage::Terminal {
                            return Err("Vast provider instance terminated before startup".into());
                        }
                        if let Some(rate) = observed.rate {
                            if let Some(limit) = price {
                                limit.verify(rate)?;
                            }
                            if observed.stage == Stage::Running
                                && Instant::now() < until
                                && active.alive()?
                            {
                                active.hourly_rate = rate;
                                return tunnel.take().ok_or("Vast tunnel state unavailable".into());
                            }
                        }
                    }
                }
                last = "provider status/rate not confirmed after service health";
            }
            pause(until, Duration::from_secs(2));
            continue;
        }
        match exact_observation(instance, timeout) {
            Ok(observed) => {
                last = observed.stage.label();
                if let Some(rate) = observed.rate {
                    if let Some(limit) = price {
                        limit.verify(rate)?;
                    }
                }
                if observed.stage == Stage::Terminal {
                    return Err("Vast provider instance terminated before startup".into());
                }
                if observed.stage == Stage::Loading && !announced_loading {
                    announced_loading = true;
                    eprintln!("Vast instance accepted; waiting for provider image/container allocation before SSH");
                }
                if observed.stage == Stage::Running {
                    if let Some(rate) = observed.rate {
                        if let Some(url_timeout) = remaining(until, Duration::from_secs(15)) {
                            match ssh_url(instance, url_timeout) {
                                Ok(url) => {
                                    if let Some(connect_limit) =
                                        remaining(until, Duration::from_secs(8))
                                    {
                                        if !announced_ssh {
                                            announced_ssh = true;
                                            eprintln!("Vast provider running, verified all-in rate ${rate:.4}/h; establishing SSH forward");
                                        }
                                        tunnel = Some(open_tunnel(
                                            instance,
                                            key,
                                            &url,
                                            connect_limit,
                                            rate,
                                        )?);
                                        next_provider_check =
                                            Instant::now() + Duration::from_secs(12);
                                        continue;
                                    }
                                }
                                Err(_) => {
                                    last = "provider running; exact SSH destination unavailable"
                                }
                            }
                        }
                    } else {
                        last = "provider running; all-in rate not reported";
                    }
                }
            }
            Err(_) => last = "exact provider status temporarily unavailable",
        }
        pause(until, Duration::from_secs(3));
    }
    Err(format!(
        "Vast startup readiness deadline reached: {last}; raw provider/SSH diagnostics suppressed"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quote_limit_checks_both_all_in_rate_and_whole_lease_budget() {
        let limit = VastPriceLimit::new(0.45, 1.25, 1800).unwrap();
        assert!(limit.verify(0.40555555).is_ok());
        assert!(limit
            .verify(0.48888888)
            .unwrap_err()
            .contains("hourly limit"));
        let total = VastPriceLimit::new(0.85, 1.20, 1800).unwrap();
        assert!(total
            .verify(0.48888888)
            .unwrap_err()
            .contains("total budget"));
        assert!(limit.verify(f64::NAN).is_err());
    }
    #[test]
    fn startup_is_bounded_by_original_lease_and_reserves_work_time() {
        let begin = Instant::now();
        let end = begin + Duration::from_secs(1800);
        assert_eq!(
            batch_readiness_deadline(end, 1800),
            begin + Duration::from_secs(900)
        );
        let end = begin + Duration::from_secs(600);
        assert_eq!(
            batch_readiness_deadline(end, 600),
            begin + Duration::from_secs(400)
        );
        let end = begin + Duration::from_secs(180);
        assert_eq!(
            batch_readiness_deadline(end, 180),
            begin + Duration::from_secs(60)
        );
    }
    #[test]
    fn expired_readiness_does_not_attempt_provider_or_ssh() {
        let key = tempfile::NamedTempFile::new().unwrap();
        let expired = Instant::now() - Duration::from_millis(1);
        let error = match vast_tunnel(19, key.path(), expired, None) {
            Ok(_) => panic!("an expired lease must not start SSH"),
            Err(error) => error,
        };
        assert!(error.contains("readiness deadline reached"));
        assert!(remaining(expired, Duration::from_secs(15)).is_none());
    }
    #[test]
    fn diagnostics_are_static_and_private() {
        let raw = b"root@private.example: Permission denied (publickey). /private/key SECRET";
        assert_eq!(Diagnostic::classify(raw), Diagnostic::Authentication);
        assert!(!Diagnostic::classify(raw).label().contains("private"));
        assert_eq!(
            Diagnostic::classify(b"REMOTE HOST IDENTIFICATION HAS CHANGED!"),
            Diagnostic::HostKey
        );
        assert_eq!(
            Diagnostic::classify(b"channel 2: open failed: connect failed: Connection refused"),
            Diagnostic::ServiceNotListening
        );
        assert!(!Diagnostic::ServiceNotListening.permanent());
    }
}
