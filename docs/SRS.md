<p align="center">
  <a href="../README.md"><img src="assets/punch-logo.svg" width="520" alt="Punch"></a>
</p>

# Punch — Software Requirements Specification (SRS)
**Version:** 1.0  
**Author:** Syed Mannan Saood  
**Status:** Draft  
**Last Updated:** April 2026

---

## 1. Introduction

### 1.1 Purpose
This document defines the complete software requirements for **Punch** — an ephemeral peer-to-peer connectivity tool that enables direct connections between devices on different networks without VPNs, accounts, or persistent network overlays.

### 1.2 Scope
Punch consists of four components:
- A **signalling server** (Go) — stateless matchmaker
- A **core CLI** (Rust) — pairing, files, ports, pipes, chat
- A **local dashboard** (Svelte) — session observability, local logs only
- A **developer library** (Rust) — embeddable core for third-party apps

### 1.3 Definitions

| Term | Definition |
|------|-----------|
| **Hole Punching** | NAT traversal technique where two peers simultaneously send packets to each other's public endpoints to establish a direct path |
| **Symmetric NAT** | A NAT type that assigns a different external port for each destination, blocking hole punching |
| **Relay** | A server that forwards encrypted traffic when direct connection fails |
| **Code** | A slot number (4 digits) and a secret (6 characters), such as `7421-K7M-Q2X` |
| **T-No / Q-No** | Labels for codes that allow one session / several sessions |
| **Pairing** | Both devices prove that they know the secret and exchange connection keys |
| **Signalling** | Introducing two devices through the server so that they can pair |

### 1.4 References
- RFC 9382 — SPAKE2
- RFC 9000 — QUIC

---

## 2. Overall Description

### 2.1 Product Perspective

Punch sits in the gap between:
- **Too heavy**: Tailscale, WireGuard (full VPN mesh, persistent, identity-tied)
- **Too coupled**: ngrok (cloud-dependent, traffic through their servers)
- **Too manual**: Port forwarding (router access, static IPs, maintenance)

Punch is ephemeral, zero-trust, and self-hostable. It does one thing exceptionally well.

### 2.2 Product Philosophy

1. **Ephemeral by default** — connections exist for a session, not forever
2. **Untrusted server** — it introduces devices and cannot join or read a connection
3. **Zero data** — no accounts, no telemetry, no central logs
4. **Zero profit** — AGPL-3.0 licensed, fully open source, no premium tier
5. **Transparent** — users always know the connection state and why

### 2.3 User Classes

| User | Description |
|------|-------------|
| **Developer** | Wants to share localhost, embed Punch in their app, use CLI in scripts |
| **Homelab user** | Wants devices to connect without VPN or port forwarding |
| **Power user** | Self-hosts the server, audits logs via dashboard |
| **Open source contributor** | Builds on or contributes to Punch |

### 2.4 Operating Environment
- **CLI**: Linux, macOS, Windows (primary: Linux/macOS)
- **Server**: Linux (Docker supported)
- **Dashboard**: Any modern browser (runs locally)
- **Network**: WiFi preferred; Mobile/corporate may fall back to relay

---

## 3. Functional Requirements

### 3.1 Signalling Server (Go)

#### FR-S1: Introduction
The server SHALL assign a free slot to a host and connect one guest at a time to it.

#### FR-S2: No Storage
The server SHALL keep all state in memory and SHALL NOT write session data to disk or a database.

#### FR-S3: No Secrets
The server SHALL NOT receive the secret part of a code, and clients SHALL NOT rely on the server's honesty.

#### FR-S4: Limits
The server SHALL limit connections and attempts for each client address.

#### FR-S5: No Payload
The server SHALL NOT carry files, port traffic, pipes or chat.

#### FR-S6: Concurrency
The server SHALL handle multiple simultaneous sessions using Go goroutines. No external queue is required for v1.

#### FR-S7: Self-Hostable
The server SHALL be deployable via a single binary or Docker container with zero external dependencies.

#### FR-S8: Configuration
The server SHALL be configurable via environment variables:
- `PUNCH_PORT` — listening port (default: 8080)
- `PUNCH_MAX_SESSIONS` — max concurrent sessions (default: 1000)
- `PUNCH_TRUST_PROXY` — rate-limit by `X-Forwarded-For`; only behind a reverse proxy (default: false)

---

### 3.2 Core CLI (Rust)

#### FR-C1: Codes
A code SHALL work only while the command that made it is running, for one session or for `--uses N` sessions one after another. Five wrong attempts SHALL cancel it.

#### FR-C2: Paired Device Only
After pairing, the host SHALL accept only the paired device, and only for the operation the code was made for.

#### FR-C3: Connection
The CLI SHALL connect directly when possible and otherwise through an encrypted relay, without user intervention. `PUNCH_RELAY` SHALL select other relays or none. It SHALL keep looking for a direct path while a relay is in use. With `--direct-only` on either side it SHALL NOT send session data through a relay on purpose, and SHALL refuse the session instead. Paired devices MAY still use an encrypted relay to prove who they are and to agree on what the session is, such as the names of the files.

#### FR-C4: Interruptions
A session that ends because the connection was lost SHALL NOT use the code up.

#### FR-C5: Consent
Receiving a file and using a port SHALL ask first.

#### FR-C6: Connection State
The CLI SHALL say whether the connection is direct or relayed, and when the other device leaves.

#### FR-C8: Custom Server
The CLI SHALL accept a `--server` flag to point at a self-hosted signalling server:
```bash
punch connect 7421-K7M-Q2X --server wss://your-server.com
```

#### FR-C9: Local Session Logging
The CLI SHALL optionally write session logs to a local file (`~/.punch/logs/sessions.json`). Logging SHALL be opt-in, disabled by default.

#### FR-C10: Log Schema
Each log entry SHALL contain:
```json
{
  "session_id": "uuid",
  "token_type": "T-No | Q-No",
  "connection_type": "direct | relay",
  "started_at": "ISO8601",
  "ended_at": "ISO8601",
  "duration_seconds": 142,
  "bytes_sent": 1024000,
  "bytes_received": 2048000
}
```

Logs SHALL NOT contain codes or messages.

---

### 3.3 Local Dashboard (Svelte)

#### FR-D1: Local Only
The dashboard SHALL run entirely on localhost (`http://localhost:7777`). It SHALL NOT make any external network requests.

#### FR-D2: Log Reading
The dashboard SHALL read session logs from `~/.punch/logs/sessions.json` only.

#### FR-D3: Session History
The dashboard SHALL display:
- Session list with timestamps
- Connection type (direct / relay)
- Duration and data transferred
- Per-session breakdown

#### FR-D5: No External Dependencies at Runtime
The dashboard SHALL be a compiled static build. No CDN calls, no external fonts, no analytics.

---

### 3.4 Developer Library (Rust)

#### FR-L1: Embeddable Core
The library SHALL expose pairing, files, ports, pipes and chat as a Rust crate publishable to crates.io.

#### FR-L2: Simple API
```rust
let client = PunchClient::new("wss://your-server.com");
client.receive_file("7421-K7M-Q2X", "./downloads", ConsentDecision::Accept).await?;
```

#### FR-L3: Async First
The library SHALL be built on Tokio and expose async interfaces throughout.

---

## 4. Non-Functional Requirements

### 4.1 Performance
- Handshake to direct connection: **< 3 seconds** on WiFi
- Handshake to relay connection: **< 8 seconds**
- Server memory per session: **< 1MB**
- CLI binary size: **< 10MB**

### 4.2 Security
- All traffic SHALL be encrypted between the two devices, relayed or not
- Codes SHALL come from a cryptographic random generator
- No credentials, emails, or personal data SHALL ever be collected

### 4.3 Reliability
- The server SHALL drop guests that do not finish pairing and hosts that stop answering
- Relay fallback SHALL be automatic and transparent to the user

### 4.4 Portability
- Server deployable via single binary or Docker
- CLI distributed via `cargo install`, Homebrew, and prebuilt binaries
- No runtime dependencies required on client machines

### 4.5 Observability
- Server SHALL expose a `/health` endpoint
- Server SHALL expose a `/metrics` endpoint (Prometheus-compatible) as opt-in
- CLI SHALL support `--verbose` flag for debug output

---

## 5. System Constraints

### 5.1 What Punch Will NOT Do
- Store any user data centrally
- Require account creation or email verification
- Maintain persistent network overlays
- Charge money or have a premium tier
- Operate as a general-purpose VPN

### 5.2 Known Limitations
- Symmetric NAT on both sides prevents a direct connection, unless both have IPv6 or a router opens a port. On one side it makes the connection slower to become direct
- Relay fallback introduces latency overhead
- Both devices need Punch running; there is no permanent access yet
- Remote shell is not part of v1

---

## 6. Data Flow

### 6.1 Connection Flow
```
1. Device A asks the server for a slot, adds its own secret, and shows the code
2. Device B enters the code; the server connects the two for pairing
3. Both prove that they know the secret and exchange connection keys
4. They connect over QUIC, directly or through a relay, and check those keys
5. The session ends; the code is gone unless it allows more sessions
```

### 6.2 Data the Server Sees
```
Sees: slot number, network addresses, connection times, encrypted pairing messages
Does not see: the secret part of the code, file names, contents, ports, messages
Stores on disk: nothing
```

---

## 7. Acceptance Criteria

| ID | Criteria |
|----|---------|
| AC-1 | Two devices on different WiFi networks connect in < 3 seconds |
| AC-2 | Two devices on symmetric NAT connect via relay in < 8 seconds |
| AC-3 | Server binary runs with zero config on a fresh Linux machine |
| AC-4 | Dashboard loads and shows session history with no internet connection |
| AC-5 | A device that does not know the full code cannot connect |
| AC-6 | `punch connect` with custom `--server` flag works against self-hosted instance |
| AC-7 | Neither the server operator nor the relay operator can read traffic |
