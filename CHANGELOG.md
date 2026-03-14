# Changelog

All notable changes to this project will be documented in this file.

The format is based on Keep a Changelog, adapted for the current stage of the project.

## [0.1.0] - 2026-03-14

### Added

- Initial Rust implementation of `routeguard` for macOS.
- `run` command for foreground daemon execution.
- `check` command for config validation and current route-state inspection.
- `install` command for automated system installation with `LaunchDaemon` registration.
- `uninstall` command for automated service removal with optional config purge.
- `print-example-config` command for generating a starter TOML config.
- TOML-based multi-rule configuration model.
- Interactive first-install config generation when `/etc/routeguard/config.toml` does not exist.
- Existing-config behavior summary during installation before service activation.
- Managed binary installation to `/usr/local/libexec/routeguard/routeguard`.
- Automatic `LaunchDaemon` generation at `/Library/LaunchDaemons/com.routeguard.daemon.plist`.
- Startup self-check for protected routes before entering watch mode.
- PF_ROUTE-based event-driven watch loop for macOS route changes.
- Automatic route repair via `route delete` + `route add -interface`.
- Debounce and retry-backoff controls for noisy route-change environments.
- Structured logging suitable for `launchd`-managed execution.
- Example config file and example `plist`.
- Product PRD and README for installation, operation, and troubleshooting.

### Changed

- Standardized the V1 product scope around a narrow goal: protect explicitly configured subnets from route drift instead of acting as a general route manager.
- Finalized the default system paths for config, managed binary, log file, and `LaunchDaemon`.
- Refined install and uninstall UX to minimize manual `launchctl` and filesystem steps.

### Fixed

- Corrected macOS `route` command argument ordering so route inspection and repair work correctly on real systems.
- Verified real-world repair behavior for `172.30.0.0/16 -> bridge0` under an active Tailscale exit-node setup.

### Verified

- `cargo build` succeeds for the debug profile.
- `cargo build --release` succeeds for the optimized release profile.
- `install` / `uninstall` works against a temporary smoke-test setup.
- Real bridge-subnet drift on macOS can be detected and repaired back to `bridge0`.
