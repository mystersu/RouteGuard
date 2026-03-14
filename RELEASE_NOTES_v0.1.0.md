# RouteGuard v0.1.0 Release Notes

## Summary

`v0.1.0` is the first usable release of RouteGuard.

This release focuses on one concrete macOS problem: a subnet that should stay on a local interface such as `bridge0` gets rewritten to the wrong interface, such as `en0`, by Tailscale exit-node behavior or other network changes.

RouteGuard detects that drift and restores the route automatically.

The scope is intentionally narrow. RouteGuard is not a general route manager. It is a system daemon for guarding explicitly configured routes.

## Highlights

- `run` for foreground daemon execution
- `check` for route/config inspection
- `install` / `uninstall` for automated `LaunchDaemon` management
- interactive first-install config generation
- TOML-based multi-rule config
- startup self-check and event-driven route monitoring
- automatic route repair with debounce and retry backoff

## Validation

- `cargo build` and `cargo build --release` both succeeded
- temporary install/uninstall smoke test succeeded
- real macOS bridge-network drift was reproduced and repaired
- in a live Tailscale environment, `172.30.0.0/16` drifted to `en0` and was repaired back to `bridge0`

## Known limitations

- The daemon currently reacts to relevant PF_ROUTE event types, then re-evaluates all enabled rules instead of doing deep per-message route-target extraction.
- No GUI or menu bar app is included.
- No SIGHUP config hot-reload in `v0.1.0`.
- No packaging or Homebrew distribution yet.
