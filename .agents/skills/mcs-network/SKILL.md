---
name: mcs-network
description: "Use when code reaches outside the PC (an HTTP download, a new service or host), or when changing online mode: the state (Online / Mirrors only / Offline), groups and their On / Ask / Off, mirrors, the proxy, metered connections, the administrator's policy, the status indicator, SETTINGS > Online services or outside links."
---

# Outside requests (RFC #148)

## One gate
- Every request that leaves the PC goes through `mcs-net` (`crates/mcs-net/src/lib.rs`): `get` (a
  `Request`: size limit, text, bytes or a stream, back-off key), `exists`, `check`, `connect_tcp`
  (NTRIP), `check_stream` (asked before a library connects by itself: RTSP, WebRTC media). No other
  crate, nor the app, depends on or names an HTTP client:
  `crates/mcs-net/tests/one_gate.rs`.
- Never on the UI thread (`mcs-ui`).
- Certificates are checked against the system's store, never a bundled list. The OS's own
  revocation lookups are the one exception to the gate (README).
- Each request names its `Service`; a new outside host is a new row in
  `crates/mcs-net/src/services.rs` (hosts, group, whether it reveals the location, whether it is a
  large download). The gate refuses a URL that isn't its service's.
- Loopback is always allowed; LAN cameras also Offline (`works_offline`). Vehicle links and the GCS
  relay are not HTTP and never depend on the network state.
- A caller handles a refusal (`NetError::Refused`) like a missing file: show what is cached, say why
  once. It never retries in a loop: `backoff.rs` holds a service after a 429 (or radar 403) and an
  address after a network failure.

## State, groups, policy
- `config.rs` owns the settings (`%LOCALAPPDATA%\MCS\network.json`, or `MCS_NETWORK_FILE`); `decide` is
  the whole rule. `main` loads them, with the policy, before the first request. Groups are by who
  runs the service; Google and Bing default Off.
- Mirrors only: requests go to the mirror (same paths) or the user's tile servers, nothing else.
- Ask first, and a large download on a metered connection (`metered.rs`), become a question
  (`net_ui::ask`): Allow, Just this once, Not now. Just this once is never offered for Off.
- The administrator's policy (`policy.rs`: `HKLM\Software\MCS`, or `mcs-policy.json` beside mcs.exe)
  sets or locks the state, groups, mirrors and proxy. A broken policy is locked Off. The portable
  zip ships the file, starting Off (`scripts/package.mjs`).
- The proxy (`proxy.rs`): policy, then `HTTPS_PROXY` / `HTTP_PROXY`, then Windows' own.

## UI
- `src/net_ui.rs`: the top bar's indicator, the status (looked at each second), the question.
  `src/settings_ui/online.rs`: SETTINGS > Online services, every service with its group, mirror and
  counts. The maps have no switch of their own.
- What follows the state (tiles, terrain) does so through `net_ui::follow`.
- Outside links open in the user's browser, only on a click and only with `links::open`
  (`crates/ui/mcs-pages/src/links.rs`), never `ctx.open_url`: Offline, or with the state locked by policy, it copies the
  address and says so.

## Tests and trial runs
`cargo test -p mcs-net` uses servers on 127.0.0.1. Trial runs are offline (`drive-mcs`). Never send
names, positions or project details to a service that doesn't need them.
