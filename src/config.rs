use std::collections::HashSet;
use std::fs;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use ipnet::IpNet;
use log::LevelFilter;
use serde::{Deserialize, Serialize};

pub const DEFAULT_CONFIG_DIR: &str = "/etc/routeguard";
pub const DEFAULT_CONFIG_PATH: &str = "/etc/routeguard/config.toml";
pub const DEFAULT_INSTALL_DIR: &str = "/usr/local/libexec/routeguard";
pub const DEFAULT_BINARY_NAME: &str = "routeguard";
pub const DEFAULT_PLIST_PATH: &str = "/Library/LaunchDaemons/com.routeguard.daemon.plist";
pub const DEFAULT_LOG_FILE: &str = "/var/log/routeguard.log";
pub const SERVICE_LABEL: &str = "com.routeguard.daemon";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default)]
    pub rules: Vec<RouteRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default = "default_log_level")]
    pub log_level: String,
    #[serde(default = "default_debounce_ms")]
    pub debounce_ms: u64,
    #[serde(default = "default_retry_backoff_ms")]
    pub retry_backoff_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteRule {
    pub subnet: String,
    pub target_interface: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub notes: Option<String>,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            log_level: default_log_level(),
            debounce_ms: default_debounce_ms(),
            retry_backoff_ms: default_retry_backoff_ms(),
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config: {}", path.display()))?;
        let config = toml::from_str::<Self>(&raw)
            .with_context(|| format!("failed to parse config: {}", path.display()))?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        parse_level_filter(&self.general.log_level)?;
        if self.rules.is_empty() {
            bail!("config contains no rules");
        }

        let mut seen_subnets = HashSet::new();
        for (index, rule) in self.rules.iter().enumerate() {
            let rule_index = index + 1;
            rule.parsed_subnet().with_context(|| {
                format!("rules[{index}].subnet is not a valid CIDR: {}", rule.subnet)
            })?;
            if !is_valid_interface_name(&rule.target_interface) {
                bail!(
                    "rules[{index}].target_interface has invalid characters: {}",
                    rule.target_interface
                );
            }
            let subnet_key = rule.subnet.trim().to_owned();
            if !seen_subnets.insert(subnet_key.clone()) {
                bail!("duplicate subnet detected in config: {subnet_key}");
            }
            if rule.subnet.trim().is_empty() {
                bail!("rules[{index}].subnet must not be empty");
            }
            if rule.target_interface.trim().is_empty() {
                bail!("rules[{index}].target_interface must not be empty");
            }
            if rule_index == 0 {
                unreachable!();
            }
        }

        Ok(())
    }

    pub fn enabled_rules(&self) -> Vec<&RouteRule> {
        self.rules.iter().filter(|rule| rule.enabled).collect()
    }

    pub fn enabled_rule_count(&self) -> usize {
        self.rules.iter().filter(|rule| rule.enabled).count()
    }

    pub fn behavior_summary(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("- log level: {}", self.general.log_level));
        lines.push(format!("- debounce: {}ms", self.general.debounce_ms));
        lines.push(format!(
            "- retry backoff: {}ms",
            self.general.retry_backoff_ms
        ));
        lines.push(format!("- enabled rules: {}", self.enabled_rule_count()));
        lines.push(String::new());
        lines.push("Behavior summary:".to_string());

        for rule in self.enabled_rules() {
            lines.push(format!(
                "- protect subnet {} via interface {}",
                rule.subnet, rule.target_interface
            ));
        }

        lines.push(String::new());
        lines.push("The daemon will:".to_string());
        lines.push("- start automatically at boot".to_string());
        lines.push("- watch route changes on macOS".to_string());
        lines.push("- restore the above routes when they drift".to_string());
        lines.join("\n")
    }

    pub fn example_toml() -> Result<String> {
        Ok(format!("{}\n", include_str!("../config.example.toml").trim_end()))
    }

    pub fn example() -> Self {
        Self {
            general: GeneralConfig::default(),
            rules: vec![RouteRule {
                subnet: "172.30.0.0/16".to_string(),
                target_interface: "bridge0".to_string(),
                enabled: true,
                notes: Some("OrbStack / VM bridge".to_string()),
            }],
        }
    }

    pub fn minimal(subnet: String, target_interface: String) -> Self {
        Self {
            general: GeneralConfig::default(),
            rules: vec![RouteRule {
                subnet,
                target_interface,
                enabled: true,
                notes: Some("Generated by routeguard install".to_string()),
            }],
        }
    }

    pub fn write_to_path(&self, path: &Path) -> Result<()> {
        let serialized = Self::to_pretty_toml(self)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config directory: {}", parent.display()))?;
        }
        fs::write(path, serialized)
            .with_context(|| format!("failed to write config: {}", path.display()))?;
        Ok(())
    }

    fn to_pretty_toml(config: &Self) -> Result<String> {
        let mut serialized = toml::to_string_pretty(config)?;
        serialized.push('\n');
        Ok(serialized)
    }
}

impl RouteRule {
    pub fn parsed_subnet(&self) -> Result<IpNet> {
        self.subnet
            .parse::<IpNet>()
            .map_err(|err| anyhow!(err))
    }
}

pub fn parse_level_filter(level: &str) -> Result<LevelFilter> {
    match level.trim().to_ascii_lowercase().as_str() {
        "trace" => Ok(LevelFilter::Trace),
        "debug" => Ok(LevelFilter::Debug),
        "info" => Ok(LevelFilter::Info),
        "warn" => Ok(LevelFilter::Warn),
        "error" => Ok(LevelFilter::Error),
        other => bail!("unsupported log level: {other}"),
    }
}

pub fn is_valid_interface_name(input: &str) -> bool {
    !input.trim().is_empty()
        && input
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

fn default_log_level() -> String {
    "info".to_string()
}

fn default_debounce_ms() -> u64 {
    500
}

fn default_retry_backoff_ms() -> u64 {
    1_000
}

fn default_enabled() -> bool {
    true
}
