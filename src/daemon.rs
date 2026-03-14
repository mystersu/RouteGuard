use std::os::fd::RawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use env_logger::Builder;
use log::{debug, error, info, warn};

use crate::config::{parse_level_filter, AppConfig, RouteRule, DEFAULT_CONFIG_PATH};
use crate::route::{current_route, interface_exists, repair_route, route_matches};

static TERMINATE: AtomicBool = AtomicBool::new(false);

const RTM_ADD: u8 = 0x1;
const RTM_DELETE: u8 = 0x2;
const RTM_CHANGE: u8 = 0x3;
const RTM_NEWADDR: u8 = 0xc;
const RTM_DELADDR: u8 = 0xd;
const RTM_IFINFO: u8 = 0xe;

#[derive(Debug, Default, Clone)]
struct RuleRuntime {
    last_attempt: Option<Instant>,
    last_failure: Option<Instant>,
    suppressed_events: u64,
}

#[derive(Debug, Clone, Copy)]
enum Trigger {
    Startup,
    RouteEvent(RouteEventKind),
}

#[derive(Debug, Clone, Copy)]
enum RouteEventKind {
    Add,
    Delete,
    Change,
    NewAddr,
    DelAddr,
    IfInfo,
}

impl RouteEventKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Add => "RTM_ADD",
            Self::Delete => "RTM_DELETE",
            Self::Change => "RTM_CHANGE",
            Self::NewAddr => "RTM_NEWADDR",
            Self::DelAddr => "RTM_DELADDR",
            Self::IfInfo => "RTM_IFINFO",
        }
    }
}

pub fn command_check(config_path: Option<PathBuf>) -> Result<()> {
    let config_path = config_path.unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let config = AppConfig::load(&config_path)?;
    config.validate()?;

    println!("Loaded config: {}", config_path.display());
    println!();
    println!("{}", config.behavior_summary());
    println!();
    println!("Current route state:");

    for rule in config.enabled_rules() {
        let interface_state = if interface_exists(&rule.target_interface) {
            "present"
        } else {
            "missing"
        };
        match current_route(rule) {
            Ok(snapshot) => {
                let status = if route_matches(rule, &snapshot) {
                    "OK"
                } else {
                    "DRIFT"
                };
                let observed_interface = snapshot.interface.as_deref().unwrap_or("<none>");
                let gateway = snapshot.gateway.as_deref().unwrap_or("<none>");
                println!(
                    "- {} via {} => status={}, current_interface={}, gateway={}, interface_exists={}",
                    rule.subnet,
                    rule.target_interface,
                    status,
                    observed_interface,
                    gateway,
                    interface_state,
                );
            }
            Err(err) => {
                println!(
                    "- {} via {} => error while reading route: {}",
                    rule.subnet, rule.target_interface, err
                );
            }
        }
    }

    Ok(())
}

pub fn command_run(config_path: Option<PathBuf>) -> Result<()> {
    ensure_root()?;

    let config_path = config_path.unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let config = AppConfig::load(&config_path)?;
    config.validate()?;
    init_logger(&config.general.log_level)?;
    install_signal_handlers()?;

    let enabled_rules = config
        .enabled_rules()
        .into_iter()
        .cloned()
        .collect::<Vec<RouteRule>>();
    if enabled_rules.is_empty() {
        bail!("config has no enabled rules");
    }

    info!("starting routeguard with config {}", config_path.display());
    info!("loaded {} enabled rule(s)", enabled_rules.len());
    for line in config.behavior_summary().lines() {
        info!("{line}");
    }

    let mut states = vec![RuleRuntime::default(); enabled_rules.len()];
    let debounce = Duration::from_millis(config.general.debounce_ms);
    let retry_backoff = Duration::from_millis(config.general.retry_backoff_ms);

    for (rule, state) in enabled_rules.iter().zip(states.iter_mut()) {
        if let Err(err) = reconcile_and_record(rule, state, Trigger::Startup, debounce, retry_backoff)
        {
            error!("startup check failed for {}: {err:#}", rule.subnet);
        }
    }

    let socket = RouteSocket::open()?;
    info!("listening for PF_ROUTE events");

    while !TERMINATE.load(Ordering::Relaxed) {
        let Some(event) = socket.wait_for_event()? else {
            break;
        };
        debug!("received route event: {}", event.as_str());

        for (rule, state) in enabled_rules.iter().zip(states.iter_mut()) {
            if let Err(err) =
                reconcile_and_record(rule, state, Trigger::RouteEvent(event), debounce, retry_backoff)
            {
                error!("route reconciliation failed for {}: {err:#}", rule.subnet);
            }
        }
    }

    info!("routeguard exiting");
    Ok(())
}

fn reconcile_and_record(
    rule: &RouteRule,
    state: &mut RuleRuntime,
    trigger: Trigger,
    debounce: Duration,
    retry_backoff: Duration,
) -> Result<()> {
    let result = reconcile_rule(rule, state, trigger, debounce, retry_backoff);
    match result {
        Ok(()) => {
            state.last_failure = None;
            Ok(())
        }
        Err(err) => {
            state.last_failure = Some(Instant::now());
            Err(err)
        }
    }
}

fn reconcile_rule(
    rule: &RouteRule,
    state: &mut RuleRuntime,
    trigger: Trigger,
    debounce: Duration,
    retry_backoff: Duration,
) -> Result<()> {
    if !interface_exists(&rule.target_interface) {
        warn!(
            "target interface {} is currently missing for subnet {}",
            rule.target_interface, rule.subnet
        );
        return Ok(());
    }

    let now = Instant::now();
    if let Trigger::RouteEvent(event) = trigger {
        if let Some(last_attempt) = state.last_attempt {
            if now.duration_since(last_attempt) < debounce {
                state.suppressed_events += 1;
                debug!(
                    "debounced {} for {} via {} (suppressed={})",
                    event.as_str(),
                    rule.subnet,
                    rule.target_interface,
                    state.suppressed_events
                );
                return Ok(());
            }
        }
        if let Some(last_failure) = state.last_failure {
            if now.duration_since(last_failure) < retry_backoff {
                debug!(
                    "backoff active for {} via {}, skipping repair attempt",
                    rule.subnet, rule.target_interface
                );
                return Ok(());
            }
        }
    }

    state.last_attempt = Some(now);
    let snapshot = current_route(rule)?;
    if route_matches(rule, &snapshot) {
        match trigger {
            Trigger::Startup => info!(
                "startup check healthy for {} via {} (interface={}, gateway={})",
                rule.subnet,
                rule.target_interface,
                snapshot.interface.as_deref().unwrap_or("<none>"),
                snapshot.gateway.as_deref().unwrap_or("<none>")
            ),
            Trigger::RouteEvent(event) => debug!(
                "{} left route healthy for {} via {} (interface={}, gateway={})",
                event.as_str(),
                rule.subnet,
                rule.target_interface,
                snapshot.interface.as_deref().unwrap_or("<none>"),
                snapshot.gateway.as_deref().unwrap_or("<none>")
            ),
        }
        state.suppressed_events = 0;
        return Ok(());
    }

    let trigger_name = match trigger {
        Trigger::Startup => "startup-self-check",
        Trigger::RouteEvent(event) => event.as_str(),
    };
    warn!(
        "route drift detected after {} for {}: expected interface {}, observed interface {}, gateway {}, query ip {}",
        trigger_name,
        rule.subnet,
        rule.target_interface,
        snapshot.interface.as_deref().unwrap_or("<none>"),
        snapshot.gateway.as_deref().unwrap_or("<none>"),
        snapshot.query_ip,
    );
    debug!("route snapshot output for {}: {}", rule.subnet, snapshot.raw_output.trim());

    repair_route(rule)?;
    state.suppressed_events = 0;
    info!(
        "route repaired for {} via {}",
        rule.subnet, rule.target_interface
    );
    Ok(())
}

fn init_logger(level: &str) -> Result<()> {
    let filter = parse_level_filter(level)?;
    let mut builder = Builder::new();
    builder.filter_level(filter).format_timestamp_secs();
    builder
        .try_init()
        .map_err(|err| anyhow!("failed to initialize logger: {err}"))
}

fn ensure_root() -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        bail!("run must be executed as root; use sudo or LaunchDaemon")
    } else {
        Ok(())
    }
}

fn install_signal_handlers() -> Result<()> {
    unsafe {
        if libc::signal(libc::SIGTERM, handle_signal as libc::sighandler_t) == libc::SIG_ERR {
            return Err(std::io::Error::last_os_error())
                .context("failed to install SIGTERM handler");
        }
        if libc::signal(libc::SIGINT, handle_signal as libc::sighandler_t) == libc::SIG_ERR {
            return Err(std::io::Error::last_os_error())
                .context("failed to install SIGINT handler");
        }
    }
    Ok(())
}

extern "C" fn handle_signal(_: libc::c_int) {
    TERMINATE.store(true, Ordering::Relaxed);
}

struct RouteSocket {
    fd: RawFd,
}

impl RouteSocket {
    fn open() -> Result<Self> {
        #[cfg(target_os = "macos")]
        {
            let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, libc::AF_UNSPEC) };
            if fd < 0 {
                return Err(std::io::Error::last_os_error())
                    .context("failed to open PF_ROUTE socket");
            }
            Ok(Self { fd })
        }

        #[cfg(not(target_os = "macos"))]
        {
            bail!("RouteGuard currently supports macOS only")
        }
    }

    fn wait_for_event(&self) -> Result<Option<RouteEventKind>> {
        let mut buffer = [0u8; 4096];
        loop {
            if TERMINATE.load(Ordering::Relaxed) {
                return Ok(None);
            }

            let mut pollfd = libc::pollfd {
                fd: self.fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ready = unsafe { libc::poll(&mut pollfd, 1, 1_000) };
            if ready == 0 {
                continue;
            }
            if ready < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err).context("failed while polling PF_ROUTE socket");
            }
            if pollfd.revents & libc::POLLIN == 0 {
                continue;
            }

            let received = unsafe { libc::recv(self.fd, buffer.as_mut_ptr().cast(), buffer.len(), 0) };
            if received == 0 {
                continue;
            }
            if received < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err).context("failed while reading PF_ROUTE socket");
            }

            if let Some(event) = parse_route_event(&buffer[..received as usize]) {
                return Ok(Some(event));
            }
        }
    }
}

impl Drop for RouteSocket {
    fn drop(&mut self) {
        let _ = unsafe { libc::close(self.fd) };
    }
}

fn parse_route_event(bytes: &[u8]) -> Option<RouteEventKind> {
    if bytes.len() < 4 {
        return None;
    }

    match bytes[3] {
        RTM_ADD => Some(RouteEventKind::Add),
        RTM_DELETE => Some(RouteEventKind::Delete),
        RTM_CHANGE => Some(RouteEventKind::Change),
        RTM_NEWADDR => Some(RouteEventKind::NewAddr),
        RTM_DELADDR => Some(RouteEventKind::DelAddr),
        RTM_IFINFO => Some(RouteEventKind::IfInfo),
        _ => None,
    }
}
