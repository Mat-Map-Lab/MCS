---
name: mcs-network
description: "Use when code reaches outside the PC (an HTTP download, a new service or host), or when changing online mode: the state (Online / Mirrors only / Offline), groups and their On / Ask / Off, mirrors, the proxy, metered connections, the administrator's policy, the status indicator, SYSTEM > Online services, the WebView's CSP or outside links."
---

# Outside requests (RFC #148)

## One gate
- Every request that leaves the PC goes through `mcs-net` (`src-tauri/crates/mcs-net/src/lib.rs`):
  `get` (a `Request`: size limit, text, bytes or a stream, back-off key), `exists`, `check`. No other
  crate depends on an HTTP client (hyper: server only, src/remote):
  `src-tauri/crates/mcs-net/tests/one_gate.rs` fails the build.
- Certificates are checked against the system's store (`agent`: ureq's platform verifier), never
  a bundled list or a fallback to one. The OS's own revocation / root lookups during that check
  are the one exception to the gate, documented in the README; they follow the OS's settings.
- Each request names its `Service`; a new outside host is a new row in
  `src-tauri/crates/mcs-net/src/services.rs` (its hosts, its group, whether it reveals the
  location, whether it is a large download). The gate refuses a URL that isn't its service's.
- Loopback (127.0.0.1, localhost) is always allowed. Vehicle links and the GCS relay are not
  HTTP and never depend on the network state.
- A caller handles a refusal (`NetError::Refused`) like a missing file: show what is cached, say
  why once. It never retries in a loop: the gate's back-off (`backoff.rs`) holds a service after
  a 429 (or radar 403) and an address after a network failure.

## State, groups, policy
- `config.rs` owns the settings (saved in `%LOCALAPPDATA%\MCS\network.json`, or
  `MCS_NETWORK_FILE`); `decide` is the whole rule. Groups are by who runs the service
  (ArduPilot's terrain apart from its downloads); Google and Bing default Off.
- Mirrors only: requests go to the mirror (same paths) or the user's tile servers, nothing else.
- Ask first and a large download on a metered connection (`metered.rs`) emit `net-ask`; the UI
  answers with `net_answer` (Allow, Just this once, Not now). Just this once is never offered
  for Off.
- The administrator's policy (`policy.rs`: `HKLM\Software\MCS`, or `mcs-policy.json` beside
  mcs.exe) sets or locks the state, groups and mirrors, the allowed mirror hosts and the proxy.
  A broken policy is locked Off. The portable zip ships the file, starting Off
  (`scripts/portable-zip.ps1`).
- The proxy (`proxy.rs`): policy, then `HTTPS_PROXY` / `HTTP_PROXY`, then Windows' own (PAC,
  auto-detect).

## UI
- The app wiring is `src-tauri/src/net.rs`; the UI reads it through `src/core/network.ts`. The
  state's editor and a group's editor are in `src/system/netSettings.tsx`, used by the top bar's
  indicator and SYSTEM > Online services (the maps have no switch of their own; the web planner
  always downloads terrain). That page also holds Google / Bing (their groups), the user's tile
  servers (`src/system/TileServersEditor.tsx`) and the parameter dictionaries, whose downloads
  say why while blocked (`useDownloadsBlocked`).
- Outside links open only through `openExternal` (`src/core/externalLinks.ts`); while offline or
  locked, their address is copied instead. Every window installs the link guard.
- The WebView's CSP (`src-tauri/tauri.conf.json`) allows only MCS's own protocols: nothing in
  the UI fetches from outside. Never add an outside host to it; fetch in Rust through the gate.
  It applies to built apps only: check a CSP change in a release build (`drive-mcs`).
- WebView2: SmartScreen is turned off per window (`no_smartscreen` in `src-tauri/src/lib.rs`).
  Add no browser flags: wry's defaults are replaced by any you set.

## Reporting
`report()` (counts per service, refusals, the proxy's source) goes into Report an issue; each
kind of refusal is logged once per group, never per request.
