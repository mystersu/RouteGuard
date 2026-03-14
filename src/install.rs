use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use ipnet::IpNet;

use crate::config::{
    AppConfig, DEFAULT_BINARY_NAME, DEFAULT_CONFIG_DIR, DEFAULT_CONFIG_PATH, DEFAULT_INSTALL_DIR,
    DEFAULT_LOG_FILE, DEFAULT_PLIST_PATH, SERVICE_LABEL,
};
use crate::route::interface_exists;

#[derive(Debug)]
pub struct InstallOptions {
    pub config_path: Option<PathBuf>,
    pub install_dir: Option<PathBuf>,
    pub subnet: Option<String>,
    pub target_interface: Option<String>,
    pub yes: bool,
}

#[derive(Debug)]
pub struct UninstallOptions {
    pub config_path: Option<PathBuf>,
    pub purge_config: bool,
    pub yes: bool,
}

pub fn command_install(opts: InstallOptions) -> Result<()> {
    ensure_root("install")?;

    let config_path = opts
        .config_path
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let config = prepare_config(&config_path, &opts)?;
    let install_dir = resolve_install_dir(opts.install_dir, opts.yes)?;
    let binary_path = install_dir.join(DEFAULT_BINARY_NAME);

    println!();
    println!(
        "RouteGuard should run from a stable system path, not from Downloads/Desktop/temp."
    );
    println!("Managed binary destination: {}", binary_path.display());

    if binary_path.exists() {
        println!(
            "Existing managed binary will be overwritten: {}",
            binary_path.display()
        );
    }

    install_binary(&install_dir, &binary_path)?;
    write_launchd_plist(&binary_path, &config_path)?;
    bootstrap_service()?;

    println!();
    println!("Install complete.");
    println!("- config: {}", config_path.display());
    println!("- binary: {}", binary_path.display());
    println!("- plist: {}", DEFAULT_PLIST_PATH);
    println!();
    println!("Effective behavior:");
    println!("{}", config.behavior_summary());

    Ok(())
}

pub fn command_reload(config_path: Option<PathBuf>) -> Result<()> {
    ensure_root("reload")?;

    let plist_path = Path::new(DEFAULT_PLIST_PATH);
    if !plist_path.exists() {
        bail!(
            "RouteGuard LaunchDaemon is not installed: {}",
            plist_path.display()
        );
    }

    let config_path = config_path
        .or_else(|| read_config_path_from_plist(plist_path))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let config = AppConfig::load(&config_path)?;
    config.validate()?;
    if config.enabled_rule_count() == 0 {
        bail!("config is valid but has no enabled rules");
    }

    println!("Validated config: {}", config_path.display());
    println!();
    println!("{}", config.behavior_summary());
    println!();

    run_command(
        "/bin/launchctl",
        &["kickstart", "-k", &format!("system/{SERVICE_LABEL}")],
        "failed to reload LaunchDaemon",
    )?;

    println!("Reload complete.");
    Ok(())
}

pub fn command_uninstall(opts: UninstallOptions) -> Result<()> {
    ensure_root("uninstall")?;

    let config_path = opts
        .config_path
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
    let plist_path = Path::new(DEFAULT_PLIST_PATH);
    let managed_binary_path = read_binary_path_from_plist(plist_path)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_INSTALL_DIR).join(DEFAULT_BINARY_NAME));

    let purge_config = if opts.purge_config {
        true
    } else if is_interactive() && config_path.exists() && !opts.yes {
        confirm(
            &format!(
                "Also delete config file {}?",
                config_path.display()
            ),
            false,
        )?
    } else {
        false
    };

    let _ = bootout_service();

    if plist_path.exists() {
        fs::remove_file(plist_path)
            .with_context(|| format!("failed to remove {}", plist_path.display()))?;
        println!("Removed plist: {}", plist_path.display());
    } else {
        println!("Plist not found, skipping: {}", plist_path.display());
    }

    if managed_binary_path.exists() {
        fs::remove_file(&managed_binary_path).with_context(|| {
            format!(
                "failed to remove managed binary: {}",
                managed_binary_path.display()
            )
        })?;
        println!("Removed managed binary: {}", managed_binary_path.display());
    } else {
        println!(
            "Managed binary not found, skipping: {}",
            managed_binary_path.display()
        );
    }

    remove_dir_if_empty(managed_binary_path.parent());

    if purge_config && config_path.exists() {
        fs::remove_file(&config_path)
            .with_context(|| format!("failed to remove config: {}", config_path.display()))?;
        println!("Removed config: {}", config_path.display());
        if config_path.parent() == Some(Path::new(DEFAULT_CONFIG_DIR)) {
            remove_dir_if_empty(config_path.parent());
        }
    } else if config_path.exists() {
        println!("Config retained: {}", config_path.display());
    }

    println!("Uninstall complete.");
    Ok(())
}

fn prepare_config(path: &Path, opts: &InstallOptions) -> Result<AppConfig> {
    if path.exists() {
        let config = AppConfig::load(path)?;
        config.validate()?;
        if config.enabled_rule_count() == 0 {
            bail!(
                "config is valid but has no enabled rules; installation would produce no active guard behavior"
            );
        }

        println!("Found existing config: {}", path.display());
        println!();
        println!("{}", config.behavior_summary());

        if !opts.yes {
            if !is_interactive() {
                bail!(
                    "install needs confirmation for existing config; rerun interactively or pass --yes"
                );
            }
            println!();
            if !confirm("Continue installation?", true)? {
                bail!("installation cancelled");
            }
        }

        return Ok(config);
    }

    if let (Some(subnet), Some(target_interface)) = (&opts.subnet, &opts.target_interface) {
        let config = AppConfig::minimal(subnet.clone(), target_interface.clone());
        config.validate()?;
        if !interface_exists(target_interface) {
            bail!(
                "target interface does not exist right now: {}",
                target_interface
            );
        }
        write_config(path, &config)?;
        println!("Generated config: {}", path.display());
        return Ok(config);
    }

    if !is_interactive() {
        bail!(
            "config not found at {}; rerun interactively or provide --subnet and --target-interface",
            path.display()
        );
    }

    println!("No config found at {}.", path.display());
    println!("RouteGuard will create a minimal config for the first enabled rule.");
    let subnet = loop {
        let value = prompt_required("Protected subnet (CIDR, e.g. 172.30.0.0/16)")?;
        if value.parse::<IpNet>().is_ok() {
            break value;
        }
        eprintln!("Invalid CIDR: {value}");
    };
    let target_interface = loop {
        let value = prompt_required("Target interface (e.g. bridge0)")?;
        if interface_exists(&value) {
            break value;
        }
        eprintln!("Interface not found on this machine: {value}");
    };

    let config = AppConfig::minimal(subnet, target_interface);
    config.validate()?;
    write_config(path, &config)?;
    println!("Generated config: {}", path.display());
    Ok(config)
}

fn resolve_install_dir(install_dir: Option<PathBuf>, yes: bool) -> Result<PathBuf> {
    if let Some(path) = install_dir {
        return Ok(path);
    }

    if yes {
        return Ok(PathBuf::from(DEFAULT_INSTALL_DIR));
    }

    if !is_interactive() {
        bail!(
            "install directory needs confirmation; rerun interactively, pass --yes, or use --install-dir"
        );
    }

    let input = prompt_with_default(
        "Install managed binary into directory",
        DEFAULT_INSTALL_DIR,
    )?;
    Ok(PathBuf::from(input))
}

fn install_binary(install_dir: &Path, target_binary: &Path) -> Result<()> {
    fs::create_dir_all(install_dir)
        .with_context(|| format!("failed to create install dir: {}", install_dir.display()))?;
    fs::set_permissions(install_dir, fs::Permissions::from_mode(0o755)).with_context(|| {
        format!(
            "failed to set permissions on install dir: {}",
            install_dir.display()
        )
    })?;

    let current_exe = std::env::current_exe().context("failed to resolve current executable path")?;
    let same_path = current_exe.canonicalize().ok() == target_binary.canonicalize().ok();

    if !same_path {
        fs::copy(&current_exe, target_binary).with_context(|| {
            format!(
                "failed to copy binary from {} to {}",
                current_exe.display(),
                target_binary.display()
            )
        })?;
    }

    fs::set_permissions(target_binary, fs::Permissions::from_mode(0o755)).with_context(|| {
        format!(
            "failed to set permissions on managed binary: {}",
            target_binary.display()
        )
    })?;

    chown_root_wheel(install_dir)?;
    chown_root_wheel(target_binary)?;
    Ok(())
}

fn write_launchd_plist(binary_path: &Path, config_path: &Path) -> Result<()> {
    let plist_path = Path::new(DEFAULT_PLIST_PATH);
    if plist_path.exists() {
        let _ = bootout_service();
    }

    if let Some(parent) = plist_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create plist dir: {}", parent.display()))?;
    }

    let plist = render_plist(binary_path, config_path);
    fs::write(plist_path, plist)
        .with_context(|| format!("failed to write plist: {}", plist_path.display()))?;
    fs::set_permissions(plist_path, fs::Permissions::from_mode(0o644)).with_context(|| {
        format!("failed to set permissions on plist: {}", plist_path.display())
    })?;
    chown_root_wheel(plist_path)?;
    Ok(())
}

fn bootstrap_service() -> Result<()> {
    run_command(
        "/bin/launchctl",
        &["bootstrap", "system", DEFAULT_PLIST_PATH],
        "failed to bootstrap LaunchDaemon",
    )?;
    run_command(
        "/bin/launchctl",
        &["kickstart", "-k", &format!("system/{SERVICE_LABEL}")],
        "failed to start LaunchDaemon",
    )?;
    Ok(())
}

fn bootout_service() -> Result<()> {
    let output = Command::new("/bin/launchctl")
        .args(["bootout", "system", DEFAULT_PLIST_PATH])
        .output()
        .context("failed to execute launchctl bootout")?;

    if output.status.success() {
        return Ok(());
    }

    let text = command_output_text(&output.stdout, &output.stderr);
    if text.to_ascii_lowercase().contains("could not find service")
        || text.to_ascii_lowercase().contains("service not loaded")
        || text.to_ascii_lowercase().contains("no such process")
    {
        return Ok(());
    }

    bail!("failed to bootout LaunchDaemon: {}", text.trim())
}

fn write_config(path: &Path, config: &AppConfig) -> Result<()> {
    config.write_to_path(path)?;
    if let Some(parent) = path.parent() {
        fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).with_context(|| {
            format!("failed to set permissions on config dir: {}", parent.display())
        })?;
        chown_root_wheel(parent)?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).with_context(|| {
        format!("failed to set permissions on config: {}", path.display())
    })?;
    chown_root_wheel(path)?;
    Ok(())
}

fn ensure_root(action: &str) -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        bail!("{action} must be run as root; please use sudo");
    }
    Ok(())
}

fn is_interactive() -> bool {
    unsafe { libc::isatty(libc::STDIN_FILENO) == 1 && libc::isatty(libc::STDOUT_FILENO) == 1 }
}

fn prompt_required(prompt: &str) -> Result<String> {
    loop {
        let value = prompt_with_default(prompt, "")?;
        if !value.trim().is_empty() {
            return Ok(value);
        }
        eprintln!("A value is required.");
    }
}

fn prompt_with_default(prompt: &str, default: &str) -> Result<String> {
    if default.is_empty() {
        print!("{prompt}: ");
    } else {
        print!("{prompt} [{default}]: ");
    }
    io::stdout().flush().context("failed to flush stdout")?;

    let mut buffer = String::new();
    io::stdin()
        .read_line(&mut buffer)
        .context("failed to read user input")?;
    let trimmed = buffer.trim();
    if trimmed.is_empty() {
        Ok(default.to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

fn confirm(prompt: &str, default_yes: bool) -> Result<bool> {
    let suffix = if default_yes { "[Y/n]" } else { "[y/N]" };
    loop {
        print!("{prompt} {suffix}: ");
        io::stdout().flush().context("failed to flush stdout")?;
        let mut buffer = String::new();
        io::stdin()
            .read_line(&mut buffer)
            .context("failed to read user input")?;
        let trimmed = buffer.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            return Ok(default_yes);
        }
        match trimmed.as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => eprintln!("Please answer yes or no."),
        }
    }
}

fn render_plist(binary_path: &Path, config_path: &Path) -> String {
    let binary = xml_escape(&binary_path.display().to_string());
    let config = xml_escape(&config_path.display().to_string());
    let workdir = xml_escape(
        &binary_path
            .parent()
            .unwrap_or_else(|| Path::new("/usr/local/libexec/routeguard"))
            .display()
            .to_string(),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{binary}</string>
        <string>run</string>
        <string>--config</string>
        <string>{config}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>WorkingDirectory</key>
    <string>{workdir}</string>
    <key>StandardOutPath</key>
    <string>{log_file}</string>
    <key>StandardErrorPath</key>
    <string>{log_file}</string>
</dict>
</plist>
"#,
        label = SERVICE_LABEL,
        binary = binary,
        config = config,
        workdir = workdir,
        log_file = DEFAULT_LOG_FILE,
    )
}

fn read_binary_path_from_plist(plist_path: &Path) -> Option<PathBuf> {
    read_program_arguments_from_plist(plist_path)?
        .into_iter()
        .next()
        .map(PathBuf::from)
}

fn read_config_path_from_plist(plist_path: &Path) -> Option<PathBuf> {
    let args = read_program_arguments_from_plist(plist_path)?;
    let config_index = args.iter().position(|arg| arg == "--config")?;
    args.get(config_index + 1).map(PathBuf::from)
}

fn read_program_arguments_from_plist(plist_path: &Path) -> Option<Vec<String>> {
    let raw = fs::read_to_string(plist_path).ok()?;
    let key_index = raw.find("<key>ProgramArguments</key>")?;
    let remainder = &raw[key_index..];
    let array_start = remainder.find("<array>")?;
    let array_end = remainder.find("</array>")?;
    let array_body = &remainder[array_start + "<array>".len()..array_end];
    let mut args = Vec::new();
    let mut rest = array_body;

    loop {
        let start = rest.find("<string>")?;
        let value_start = start + "<string>".len();
        let value_end = rest[value_start..].find("</string>")? + value_start;
        args.push(xml_unescape(&rest[value_start..value_end]));
        rest = &rest[value_end + "</string>".len()..];
        if !rest.contains("<string>") {
            break;
        }
    }

    Some(args)
}

fn remove_dir_if_empty(path: Option<&Path>) {
    if let Some(dir) = path {
        let is_empty = fs::read_dir(dir)
            .ok()
            .and_then(|mut entries| entries.next().map(|_| false).or(Some(true)))
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn chown_root_wheel(path: &Path) -> Result<()> {
    run_command(
        "/usr/sbin/chown",
        &["root:wheel", &path.display().to_string()],
        &format!("failed to chown {} to root:wheel", path.display()),
    )
}

fn run_command(program: &str, args: &[&str], context: &str) -> Result<()> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("failed to execute {program}"))?;
    if output.status.success() {
        return Ok(());
    }
    let text = command_output_text(&output.stdout, &output.stderr);
    bail!("{context}: {}", text.trim())
}

fn command_output_text(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stdout).to_string();
    text.push_str(&String::from_utf8_lossy(stderr));
    text
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}
