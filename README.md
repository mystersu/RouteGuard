# RouteGuard

**Keep a macOS subnet pinned to the interface you actually want.**

[English](#routeguard) | [简体中文](#简体中文)

RouteGuard is a macOS system daemon that watches explicitly configured routes and repairs them when another component rewrites them to the wrong interface.

It started from a simple real-world failure: Tailscale Exit Node with `--exit-node-allow-lan-access` enabled, or `Allow Local Network Access` in the Tailscale Exit Nodes UI, rewrote a Thunderbolt `bridge0` route to `en0`, which broke a direct Mac-to-Mac connection. RouteGuard was built to fix that automatically.

The same problem also shows up outside Thunderbolt, anywhere macOS should keep a subnet pinned to a specific interface but VPNs, exit nodes, sleep/wake, network changes, or virtual networking tools keep rewriting the route.

## Quick start

### Build

```bash
cargo build --release
```

Release binary:

```text
target/release/routeguard
```

### Install

Interactive install:

```bash
sudo ./target/release/routeguard install
```

Non-interactive install:

```bash
sudo ./target/release/routeguard install \
  --subnet 172.30.0.0/16 \
  --target-interface bridge0 \
  --yes
```

If no config exists yet, `install` will create one for you.

After editing the installed config, apply the new config with:

```bash
sudo routeguard reload
```

## What RouteGuard does

- validates config and checks route state at startup
- watches macOS route changes via `PF_ROUTE`
- repairs protected routes when they drift away from the target interface

## Default paths

- Config: `/etc/routeguard/config.toml`
- Managed binary: `/usr/local/libexec/routeguard/routeguard`
- LaunchDaemon plist: `/Library/LaunchDaemons/com.routeguard.daemon.plist`
- Log: `/var/log/routeguard.log`

## Core concepts

- `subnet`: the destination IP range that RouteGuard should protect. In config and CLI this is expressed as CIDR, for example `172.30.0.0/16`. If you only want to protect one host, use `/32` for IPv4 or `/128` for IPv6.
- `target_interface`: the macOS interface that the protected subnet should stay pinned to, for example `bridge0`, `en0`, or `lo0`.

## Config fields

- `log_level`: logging verbosity. Supported values are `trace`, `debug`, `info`, `warn`, and `error`.
- `debounce_ms`: if multiple route events arrive for the same rule in a short burst, RouteGuard merges them within this window to avoid unnecessary repeated repairs.
- `retry_backoff_ms`: if a repair attempt fails, RouteGuard waits this many milliseconds before trying again on later events.
- `retry`: this is a behavior, not a separate config key in the current version. RouteGuard will retry after failures, and the wait time is controlled by `retry_backoff_ms`.

## Example config

```toml
# General behavior.
[general]
# Logging verbosity: trace, debug, info, warn, error.
log_level = "info"

# Event debounce window for the same rule, in milliseconds.
debounce_ms = 500

# If a repair attempt fails, wait this long before retrying on later events.
# There is no separate retry-count key in v0.1.x; this value controls retry backoff.
retry_backoff_ms = 1000

# One [[rules]] block = one protected subnet -> target interface mapping.
[[rules]]

# Destination IP range to protect, written in CIDR form.
# Use /32 for a single IPv4 host or /128 for a single IPv6 host.
subnet = "172.30.0.0/16"

# The macOS interface this subnet should stay pinned to.
target_interface = "bridge0"

# Whether this rule is active.
enabled = true

# Optional free-form note for humans.
notes = "Protect bridge0 subnet from route drift"

# To protect more than one subnet, add another [[rules]] block:
# [[rules]]
# subnet = "192.168.64.0/24"
# target_interface = "bridge100"
# enabled = true
# notes = "Second protected subnet"
```

## CLI

```bash
routeguard check --config /etc/routeguard/config.toml
sudo routeguard reload
sudo routeguard run --config /etc/routeguard/config.toml
sudo routeguard install
sudo routeguard uninstall
routeguard print-example-config
```

## Troubleshooting

Useful commands:

```bash
routeguard check --config /etc/routeguard/config.toml
sudo launchctl print system/com.routeguard.daemon
tail -n 50 /var/log/routeguard.log
```

If the route still drifts, check:

- whether `subnet` is correct
- whether `target_interface` is correct
- whether the interface currently exists
- whether another VPN or networking tool is continuously rewriting the route

---

## 简体中文

**让 macOS 上指定子网始终固定在你真正想要的网卡接口上。**

[English](#routeguard) | [简体中文](#简体中文)

RouteGuard 是一个运行在 macOS 上的系统级守护程序，用来监控你明确配置的路由规则，并在其他软件把路由改写到错误接口时自动修复。

这个项目最初是为了解决一个很具体的问题：启用 Tailscale Exit Node，并开启 `--exit-node-allow-lan-access`，也就是 Tailscale Exit Nodes 界面里的 `Allow Local Network Access` 后，原本属于 Thunderbolt 直连网络的 `bridge0` 路由被改写到了 `en0`，导致另一台 Mac 不可达。RouteGuard 就是用来自动修复这类路由漂移的。

不过，它并不局限于 Thunderbolt。只要 macOS 上某个子网本应固定在指定接口上，却不断被 VPN、Exit Node、休眠唤醒、网络切换或虚拟化网络改写路由，RouteGuard 都可以派上用场。

## 快速开始

### 构建

```bash
cargo build --release
```

发布版二进制：

```text
target/release/routeguard
```

### 安装

交互式安装：

```bash
sudo ./target/release/routeguard install
```

非交互安装：

```bash
sudo ./target/release/routeguard install \
  --subnet 172.30.0.0/16 \
  --target-interface bridge0 \
  --yes
```

如果当前还没有配置文件，`install` 会自动帮你生成。

如果你修改了已经安装的配置文件，可以用下面的命令让新配置生效：

```bash
sudo routeguard reload
```

## RouteGuard 做什么

- 校验配置并在启动时检查当前路由状态
- 通过 `PF_ROUTE` 监听 macOS 路由变化
- 当受保护路由漂移到错误接口时自动修复

## 默认路径

- 配置文件：`/etc/routeguard/config.toml`
- 受管二进制：`/usr/local/libexec/routeguard/routeguard`
- LaunchDaemon plist：`/Library/LaunchDaemons/com.routeguard.daemon.plist`
- 日志：`/var/log/routeguard.log`

## 核心概念

- `subnet`：RouteGuard 要保护的目标 IP 范围，在配置和命令行里都用 CIDR 表示，例如 `172.30.0.0/16`。如果你只想保护一个主机地址，IPv4 可以写成 `/32`，IPv6 可以写成 `/128`。
- `target_interface`：这个子网应该固定绑定到的 macOS 网卡接口，例如 `bridge0`、`en0`、`lo0`。

## 配置项说明

- `log_level`：日志级别，支持 `trace`、`debug`、`info`、`warn`、`error`。
- `debounce_ms`：同一条规则在短时间内收到多次路由事件时，RouteGuard 会在这个时间窗口内做合并，避免重复修复。
- `retry_backoff_ms`：当一次修复失败后，RouteGuard 在后续再次尝试前会等待这么多毫秒。
- `retry`：这是一个行为概念，不是当前版本里的独立配置键。当前版本的重试节奏由 `retry_backoff_ms` 控制。

## 配置示例

```toml
# 全局行为配置。
[general]

# 日志详细程度：trace / debug / info / warn / error。
log_level = "info"

# 同一规则的事件防抖窗口，单位毫秒。
debounce_ms = 500

# 修复失败后，下一次重试前的等待时间，单位毫秒。
# v0.1.x 没有单独的 retry 次数字段，这个值控制的是 retry backoff。
retry_backoff_ms = 1000

# 一个 [[rules]] 块就是一条“子网 -> 目标接口”的保护规则。
[[rules]]

# 要保护的目标 IP 范围，使用 CIDR 表示。
# 单个 IPv4 主机可以写成 /32，单个 IPv6 主机可以写成 /128。
subnet = "172.30.0.0/16"

# 这个子网应该固定绑定到的 macOS 接口。
target_interface = "bridge0"

# 这条规则是否启用。
enabled = true

# 给人看的备注，可选。
notes = "Protect bridge0 subnet from route drift"

# 如果要保护多条路径，就继续追加新的 [[rules]] 块：
# [[rules]]
# subnet = "192.168.64.0/24"
# target_interface = "bridge100"
# enabled = true
# notes = "Second protected subnet"
```

## CLI

```bash
routeguard check --config /etc/routeguard/config.toml
sudo routeguard reload
sudo routeguard run --config /etc/routeguard/config.toml
sudo routeguard install
sudo routeguard uninstall
routeguard print-example-config
```

## 排障

常用命令：

```bash
routeguard check --config /etc/routeguard/config.toml
sudo launchctl print system/com.routeguard.daemon
tail -n 50 /var/log/routeguard.log
```

如果路由仍然漂移，优先检查：

- `subnet` 是否正确
- `target_interface` 是否正确
- 目标接口当前是否存在
- 是否有其他 VPN 或网络工具持续覆盖该路由
