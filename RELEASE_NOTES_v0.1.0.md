# RouteGuard v0.1.0 Release Notes

## Summary

`v0.1.0` is the first usable release of RouteGuard.

This release focuses on one concrete problem on macOS:

- a protected local subnet, such as `172.30.0.0/16`, gets drifted away from `bridge0`
- Tailscale exit-node LAN behavior or other network changes rewrite the route
- RouteGuard detects that drift and restores the route automatically

The scope of this release is intentionally narrow. RouteGuard is not trying to be a full route manager. It is a system daemon for guarding explicitly configured routes.

## What’s included

- Foreground daemon mode with `routeguard run`
- Route/config inspection with `routeguard check`
- Automated system installation with `routeguard install`
- Automated removal with `routeguard uninstall`
- Interactive first-install config generation
- Multi-rule TOML config model
- `LaunchDaemon` integration for boot-time startup
- Startup self-check and event-driven monitoring
- Automatic route repair when a protected subnet drifts away from its target interface

## Default paths

- Config: `/etc/routeguard/config.toml`
- Managed binary: `/usr/local/libexec/routeguard/routeguard`
- LaunchDaemon plist: `/Library/LaunchDaemons/com.routeguard.daemon.plist`
- Log file: `/var/log/routeguard.log`

## Operational notes

- `install` must be run with `sudo`
- if no config exists, `install` will generate a minimal config interactively
- if a config already exists, `install` prints the effective behavior summary before continuing
- `uninstall` asks whether the config should also be purged; the default is to keep it

## Validation status

This release has been validated in two ways:

- temporary smoke-test install/uninstall flow
- real macOS bridge-network scenario with Tailscale active, where `172.30.0.0/16` drifted to `en0` and was repaired back to `bridge0`

## Known limitations

- The daemon currently reacts to relevant PF_ROUTE event types, then re-evaluates all enabled rules instead of doing deep per-message route-target extraction.
- No GUI or menu bar app is included.
- No SIGHUP config hot-reload in `v0.1.0`.
- No packaging or Homebrew distribution yet.

## Recommended next steps after v0.1.0

- add a packaged release artifact workflow
- add a richer status/debug command set
- improve PF_ROUTE message parsing to reduce unnecessary full-rule rechecks
- add signal-driven config reload
- consider a lightweight UI for visibility and config editing
