# Changelog

All notable changes to this project will be documented in this file.

## [0.1.0] - 2026-03-14

### Added

- Initial Rust implementation of RouteGuard for macOS.
- Foreground daemon mode with `run`.
- Route/config inspection with `check`.
- Automated `LaunchDaemon` installation and removal with `install` / `uninstall`.
- Interactive first-install config generation and TOML-based multi-rule config.
- Managed binary installation to `/usr/local/libexec/routeguard/routeguard`.
- Startup self-check, `PF_ROUTE`-based monitoring, automatic route repair, debounce, and retry backoff.
- README, example config, example plist, changelog, and release notes.
