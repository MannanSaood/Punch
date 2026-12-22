<p align="center">
  <img src="docs/assets/punch-logo.svg" width="720" alt="Punch — direct, ephemeral, zero-knowledge networking">
</p>

<p align="center">
  <strong>Punches through networks. Connects two devices. Gets out of the way.</strong>
</p>

<p align="center">
  No VPN · No account · No cloud middleman · No persistent overlay
</p>

<p align="center">
  <a href="https://github.com/MannanSaood/Punch/releases"><img src="https://img.shields.io/github/v/release/MannanSaood/Punch?style=flat-square&color=18181b" alt="Latest release"></a>
  <a href="https://github.com/MannanSaood/Punch/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/MannanSaood/Punch/ci.yml?branch=main&style=flat-square&label=build&color=18181b" alt="Build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-18181b?style=flat-square" alt="AGPL-3.0 license"></a>
  <img src="https://img.shields.io/badge/core-Rust-18181b?style=flat-square&logo=rust&logoColor=white" alt="Rust core">
  <img src="https://img.shields.io/badge/server-Go-18181b?style=flat-square&logo=go&logoColor=white" alt="Go server">
</p>

<p align="center">
  <a href="#quick-start"><b>Quick start</b></a> ·
  <a href="USAGE.md"><b>CLI reference</b></a> ·
  <a href="docs/SIDECAR.md"><b>Sidecar API</b></a> ·
  <a href="#how-it-works"><b>Architecture</b></a> ·
  <a href="docs/CONTRIBUTING.md"><b>Contributing</b></a> ·
  <a href="https://github.com/MannanSaood/Punch/releases"><b>Releases</b></a>
</p>

---

**One code. Two devices. A direct path when the network allows it, an encrypted
fallback when it does not, and no permanent network left behind.** Punch is a
small Rust CLI and embeddable library backed by a stateless Go matchmaker. The
server introduces peers; it does not become the product's data plane.

```console
$ punch generate
T-No: 4829
Waiting for peer...

$ punch connect 4829
Punching...
Punched! Direct connection established.
```

> Punch is built for temporary access: send a file, expose a service, open a
> monitored shell, or stream bytes—then let the connection disappear.

## Why Punch

You want to share your screen, send a file, forward a port, or access your home server from anywhere. Here's what the world offers you:

| Tool | What it actually means |
|------|----------------------|
| **ngrok** | Your traffic routes through their servers. They can read it. |
| **Tailscale** | Create an account → install → login → get assigned a VPN IP → now you're in a persistent mesh. Just to share one port. |
| **Port forwarding** | Requires router access, exposes your real IP, breaks when your ISP changes it. |
| **SSH tunnels** | Need a publicly reachable server to bounce through. |

**None of these do the simple thing:** connect Device A to Device B, directly, temporarily, and then disappear.

Punch does the simple thing.

---

## What Punch Actually Does

```mermaid
flowchart TB
  g["punch generate → T-No: 4829 — Waiting for peer..."]
  c["punch connect 4829 → Punching... — Direct connection established."]
  e["That's it. Server forgot you both exist."]
  g --> e
  c --> e
```

One code. Two devices. Done.

---

## What's Inside

| Feature | Command | Status | Transport |
|---------|---------|--------|-----------|
| P2P connection | `punch generate` / `punch connect` | **Shipped** | QUIC + relay |
| Encrypted relay fallback | automatic | **Shipped** | X25519 + ChaCha20 |
| Token access control | T-No · Q-No · P-No | **Shipped** | — |
| File transfer | `punch send` / `punch receive` | **Shipped** | Iroh QUIC |
| Port forwarding | `punch forward` | **Shipped** | Iroh QUIC |
| Remote terminal | `punch shell host` / `punch shell connect` | **Sandbox required** | Iroh QUIC + operator-configured sandbox broker + PTY |
| Local dashboard | `punch dashboard` | **Shipped** | Svelte.js |
| Data piping | `punch pipe send` / `punch pipe receive` | **Shipped** | Iroh QUIC |
| Developer library | `punch-core` crate | **Shipped in repository** | Rust |
| Local integration API | `punch-sidecar` / `punch sidecar` | **Shipped** | Authenticated localhost REST + WebSocket |

---

## Install

### Download (no Rust required)

Grab the binary for your platform from [**Releases →**](https://github.com/MannanSaood/Punch/releases)

| Platform | CLI | Sidecar |
|----------|-----|---------|
| Windows (x64) | `punch-windows-x86_64.exe` | `punch-sidecar-windows-x86_64.exe` |
| Linux (x64) | `punch-linux-x86_64` | `punch-sidecar-linux-x86_64` |
| macOS (Intel) | `punch-macos-x86_64` | `punch-sidecar-macos-x86_64` |
| macOS (Apple Silicon) | `punch-macos-arm64` | `punch-sidecar-macos-arm64` |

**Windows — add to PATH:**
```powershell
# Move punch.exe somewhere permanent, then:
$env:PATH += ";C:\path\to\punch"
```

**Linux / macOS:**
```bash
chmod +x punch-linux-x86_64
sudo mv punch-linux-x86_64 /usr/local/bin/punch
```

### Build from Source
```bash
git clone https://github.com/MannanSaood/Punch.git
cd Punch/core
cargo build --locked --release -p punch-cli -p punch-sidecar
# Binaries: target/release/punch and target/release/punch-sidecar
```

> **Note:** Punch works best on WiFi. Mobile and corporate networks fall back to encrypted relay automatically.

---

## Quick Start

### Connect two devices
```bash
# Device A
punch generate
# T-No: 4829 — share this with Device B

# Device B
punch connect 4829
# Punched! Direct connection established.
```

### Send a file (with safety checks)
```bash
# Device A
punch send invoice.pdf
# Code: 7421-K7M-Q2X — share this with Device B

# Device B
punch receive 7421-K7M-Q2X --dest ~/Downloads
# Shows: filename, size, risk level, fingerprint
# Accept? (yes/no): yes
# Verified. Saved to ~/Downloads/invoice.pdf
```

### Send a large file (resumable)
```bash
# Device A
punch send movie.mkv
# Code: 7421-K7M-Q2X — keep this running until the transfer is done

# Device B
punch receive 7421-K7M-Q2X --dest ~/Downloads
# Drop mid-transfer? Just run the same command again to continue.
```

### Forward a port (Jellyfin, dev server, anything)
```bash
# Device A — expose local Jellyfin
punch forward expose 8096

# T-No: 9182 — share this with Device B
# Fingerprint: 3a7f-12bc-88de

# Device B
punch forward connect 9182
# Verify fingerprint: 3a7f-12bc-88de
# Connect? (yes/no): yes
# TCP: localhost:54231 → remote:8096
# Open http://localhost:54231 in your browser
```

### Forward TCP + UDP (game servers, VoIP)
```bash
punch forward expose 25565 --udp   # Minecraft
punch forward connect <code> --udp
```

### Remote shell (host approves, full Iroh QUIC link)
```bash
# Device B — machine that runs the shell (prints a code)
punch shell host --server ws://localhost:8080
# Optional: punch shell host --uses 5   or   --permanent

# Device A — connect with the code / verify fingerprint
punch shell connect 4829 --server ws://localhost:8080
# Host must answer consent prompts; commands are line-mediated before reaching cmd.exe / $SHELL.
# Host: Ctrl+K kills the session; client: Ctrl+C exits.
```

### Access your home server — every time
```bash
# Home server — once
punch generate --uses 100
# Q-No: 7731
punch verify 7731

# Home server — every reconnect (no new token generated)
punch listen 7731

# Your laptop — anywhere
punch connect 7731
```

---

## Token System

The token type **is** the security policy. No settings menu, no dashboards, no OAuth.

```mermaid
flowchart TB
  t["T-No → Temporary — Single session. Expires immediately after use."]
  q["Q-No → Quantised — Expires after exactly N connections. Persisted locally."]
  p["P-No → Permanent — Lives forever. Requires explicit verification first."]
```

```bash
punch generate                  # T-No: one shot
punch generate --uses 10        # Q-No: 10 connections, then gone
punch generate --permanent      # P-No: verify before first use

punch listen <code>             # reconnect on existing token, no use consumed
punch tokens                    # see all active tokens
punch revoke <code>             # kill a token immediately
punch verify <code>             # activate a P-No token
```

**Enforcement is on your device.** The server is zero-knowledge — it never sees or stores tokens.

---

## File Transfer

Files go **directly peer to peer via Iroh QUIC**. The signalling server never sees a byte of your data.

```
< 100 MB   →  1 MB  chunks  (~100 chunks)
100 MB–1 GB →  4 MB  chunks  (~250 chunks)
1 GB–10 GB  → 16 MB  chunks  (~625 chunks)
> 10 GB     → 64 MB  chunks  (manageable state)
```

**Every transfer has:**
- 8 parallel QUIC streams (IDM-style)
- SHA256 per chunk + whole file
- Resumable — `.punch_partial` survives restarts and crashes
- Idempotent chunks — ACK-lost-after-completion is handled correctly
- Connection drops vs data corruption treated differently

**Every receive has:**
- Consent prompt before any data flows
- Risk classification: high-risk executables, archives with possible payloads, media and documents
- Session fingerprint for verbal verification with sender
- Acceptance always logged to `~/.punch/logs/transfers.json`

```bash
punch send video.mp4
punch send setup.exe              # receiver sees HIGH RISK warning

punch send video.mp4 --uses 3     # three receivers can use the code

punch receive <code>              # saves to current directory
punch receive <code> --dest ~/Downloads
punch receive <code> -d "C:\Users\UserName\Downloads"
```

---

## Port Forwarding

Forward any TCP or UDP port directly between two devices. No relay bottleneck — traffic goes peer to peer over Iroh QUIC.

**Works for:**
- Jellyfin / Plex media servers
- Vite / webpack dev servers (handles both `127.0.0.1` and `[::1]`)
- SSH (port 22)
- Databases (Postgres 5432, MySQL 3306)
- Minecraft and game servers
- Anything that listens on a port

```bash
# Expose (Device A — where the service runs)
punch forward expose 8096                    # TCP only
punch forward expose 25565 --udp            # TCP + UDP
punch forward expose 3000 --uses 5          # Q-No: 5 sessions
punch forward expose 22 --permanent         # P-No: always accessible

# Connect (Device B — where you want to access it)
punch forward connect <code>                # auto-assigns local port
punch forward connect <code> --local 8096  # specific local port
punch forward connect <code> --udp         # enable UDP
```

### Pipe raw data (stdin/stdout)
Stream logs, database dumps, or raw text directly between terminals.
```bash
# Device A — stream a local file or command output
cat database.sql | punch pipe send
# Code: 7421-K7M-Q2X — share this with Device B

# Device B — receive the stream and save/pipe it
punch pipe receive 7421-K7M-Q2X > backup.sql
```

**Security per session:**
- Iroh QUIC with peer public key authentication (no MITM possible)
- Port whitelist enforced via in-band handshake — only the agreed port, nothing else
- Session fingerprint for verbal verification
- Max 50 concurrent streams (DoS protection)
- Full audit log at `~/.punch/logs/forward.json`

---

## Security Model

```mermaid
flowchart TB
  L1["Layer 1 — Transport: Iroh QUIC · TLS 1.3 · peer public key auth"]
  L2["Layer 2 — Relay: X25519 key exchange · ChaCha20-Poly1305 — Server sees gibberish it cannot decrypt"]
  L3["Layer 3 — Authorization: Token policy enforced on your device — Port whitelist enforced in-band"]
  L4["Layer 4 — Integrity: SHA256 per chunk (files) · stream framing (ports · shell data)"]
  L5["Layer 5 — Consent: Explicit accept before file receive — Fingerprint verification before port forward"]
  L6["Layer 6 — Audit: Local logs only · never leaves your device"]
  L1 --> L2 --> L3 --> L4 --> L5 --> L6
```

**What the server sees:**

```mermaid
flowchart TB
  W1["Two devices asked to be matched (a 4-digit code, temporarily)"]
  W2["The handshake (public keys, briefly, for encryption setup)"]
  W3["Your file contents (never)"]
  W4["Your port traffic (never)"]
  W5["Your identity (never)"]
  W6["Anything after the handshake (server exits the session)"]
  W1 --- W2 --- W3 --- W4 --- W5 --- W6
```

---

## How It Works

```mermaid
flowchart TB
  subgraph signalling["Signalling"]
    SS["Punch Signalling Server — Go · stateless · forgets"]
  end
  subgraph devA["Device A"]
    A["punch CLI — Rust"]
    LA["~/.punch/ — tokens.json · logs/sessions.json · logs/transfers.json · logs/forward.json · logs/shell_sessions.json"]
  end
  subgraph devB["Device B"]
    B["punch CLI — Rust"]
    LB["~/.punch/ — tokens.json · logs/sessions.json · logs/transfers.json · logs/forward.json · logs/shell_sessions.json"]
  end
  SS <-->|WebSocket — handshake only| A
  SS <-->|WebSocket — handshake only| B
  A <-->|Iroh QUIC P2P — direct or relay.iroh| B
  A --> LA
  B --> LB
```

**Connection flow:**

```mermaid
flowchart TB
  S1["1. Device A generates a code, registers with signalling server"]
  S2["2. Device B enters the code, server matches them"]
  S3["3. Both exchange cryptographic addresses (EndpointAddr)"]
  S4["4. Server is done — exits the session, forgets everything"]
  S5["5. Iroh attempts direct QUIC connection (hole punch)"]
  S6["6. If blocked: automatic fallback to relay.iroh.network (encrypted)"]
  S7["7. All subsequent traffic is peer-to-peer"]
  S1 --> S2 --> S3 --> S4 --> S5 --> S6 --> S7
```

---

## Self-Hosting

The signalling server is tiny (stateless Go binary) and easy to self-host. You don't have to trust anyone's infrastructure.

```bash
# Docker (recommended)
docker run -p 8080:8080 \
  -e PUNCH_MAX_SESSIONS=1000 \
  user/punch-server

# From source
cd server && go run cmd/main.go

# Point CLI at your server
punch generate --server ws://your-server.com:8080
punch connect 1234 --server ws://your-server.com:8080
punch forward expose 8096 --server wss://your-server.com
punch shell host --server ws://your-server.com:8080
punch shell connect <code> --server ws://your-server.com:8080
punch pipe send                        
punch pipe receive <code>            
```

**Environment variables:**

| Variable | Default | Description |
|----------|---------|-------------|
| `PUNCH_PORT` | `8080` | Listening port |
| `PUNCH_RELAY_ENABLED` | `true` | Enable encrypted relay fallback |
| `PUNCH_MAX_SESSIONS` | `1000` | Max concurrent sessions |
| `PUNCH_TRUST_PROXY` | `false` | Take client addresses for rate limiting from `X-Forwarded-For`. Turn this on when a reverse proxy is the only way to reach the server; otherwise all its users share one limit |

The CLI reads one variable. `PUNCH_RELAY` replaces Iroh's public relays, which
carry encrypted file and pipe data when no direct path exists, with your own
relay URL. `PUNCH_RELAY=disabled` allows only direct connections.

**Public server:** `wss://129.159.21.6.nip.io` (Oracle VM; default for the CLI — override with --server)

---

## Local Data

Everything Punch stores lives on your device. Zero central storage.

| Path | Contents | When written |
|------|----------|-------------|
| `~/.punch/tokens.json` | Q-No + P-No token state | On token create |
| `~/.punch/logs/sessions.json` | Connection history | Only with `--log` |
| `~/.punch/logs/transfers.json` | Transfer accept/reject | **Always** (safety record) |
| `~/.punch/logs/forward.json` | Port forward sessions | On forward start |
| `~/.punch/logs/shell_sessions.json` | Shell session audit (host) | After shell session ends |

---

## All Commands

```bash
# Connection
punch generate                         # T-No: one-time code
punch generate --uses N                # Q-No: N-use code
punch generate --permanent             # P-No: permanent token
punch listen <code>                    # reuse existing token
punch connect <code>                   # connect to peer

# Token management  
punch tokens                           # list active tokens
punch verify <code>                    # activate P-No token
punch revoke <code>                    # kill token immediately

# File transfer
punch send <file>                      # send to peer
punch send <file> --uses N             # N receivers with one code
punch receive <code>                   # receive to current dir
punch receive <code> --dest <path>     # receive to specific path
punch receive <code> -d <path>         # short flag

# Port forwarding
punch forward expose <port>            # expose TCP port
punch forward expose <port> --udp     # expose TCP + UDP
punch forward expose <port> --uses N  # Q-No token
punch forward expose <port> --permanent # P-No token
punch forward connect <code>           # connect (auto port)
punch forward connect <code> --local <port>  # specific local port
punch forward connect <code> --udp    # enable UDP

# Remote shell
punch shell host                      # T-No: share code with client
punch shell host --uses N             # Q-No
punch shell host --permanent          # P-No (verify before first use)
punch shell connect <code>            # connect to host’s shell

# Other
punch dashboard                        # local web dashboard
punch sidecar                          # authenticated REST/WS API on 127.0.0.1:7778
punch --server <url> <command>         # custom signalling server
punch --log <command>                  # enable session logging
punch --verbose <command>              # debug output

# Data piping
punch pipe send                        # stream stdin to peer
punch pipe receive <code>              # output peer stream to stdout
```

Full reference: [USAGE.md](USAGE.md)

---

## Roadmap

```mermaid
flowchart LR
  subgraph shipped["Shipped"]
    V01["v0.1 — P2P connection + encrypted relay fallback"]
    V02["v0.2 — X25519 key exchange + ChaCha20-Poly1305 relay encryption"]
    V03["v0.3 — T-No / Q-No / P-No token enforcement + punch listen"]
    V04["v0.4 — File transfer — Iroh QUIC, IDM chunked, resumable, consent"]
    V05["v0.5 — Port forwarding — TCP + UDP, Iroh QUIC, zero bottleneck"]
    V06["v0.6 — Remote terminal — punch shell + consent + local monitoring"]
    V07["v0.7 — Local dashboard — sessions, tokens, transfers, port logs"]
    V08["v0.8 — Data piping — stdin/stdout over Iroh QUIC"]
    V09["v0.9 — Developer library — punch-core in the repository"]
    V010["v0.10 — Sidecar — local REST/WebSocket API"]
  end
  subgraph upcoming["Upcoming"]
    V10["v1.0 — Public launch — hardened, documented, distributed"]
  end
  V01 --> V02 --> V03 --> V04 --> V05 --> V06 --> V07 --> V08 --> V09 --> V010 --> V10
```

---

## Project Structure

```mermaid
flowchart TB
  root[punch/]
  root --> core[core/]
  root --> server[server/]
  root --> docs[docs/]
  root --> ghw[.github/workflows/]
  root --> docker[Dockerfile — Server container]
  root --> render[render.yaml — Render deployment config]
  root --> usage[USAGE.md — Complete command reference CLI]
  root --> sidecar_docs[docs/SIDECAR.md — Local REST/WebSocket API]
  root --> readme[README.md]

  core --> cli["punch-cli/src/ — CLI entry point + command handlers"]
  core --> library["punch-core/src/ — reusable library + internal modules"]
  core --> punch_rs["punch.rs — Hole punching engine"]
  core --> stun_rs["stun.rs — STUN NAT discovery"]
  core --> signaling_rs["signaling.rs — WebSocket signalling client"]
  core --> crypto_rs["crypto.rs — X25519 + ChaCha20 relay encryption"]
  core --> transfer_rs["transfer.rs — Iroh QUIC file transfer IDM-style"]
  core --> forward_rs["forward.rs — Iroh QUIC port forwarding TCP + UDP"]
  core --> shell_rs["shell.rs — Remote shell over Iroh QUIC + PTY"]
  core --> shellcfg_rs["shell_config.rs — Shell blocklist, suspicious patterns, logs"]
  core --> safety_rs["safety.rs — Risk classification + consent prompts"]
  core --> token_rs["token.rs — Token generation"]
  core --> tokenstore_rs["token_store.rs — Token persistence + enforcement"]
  core --> logger_rs["logger.rs — Local session logging"]
  core --> dash_rs["dashboard_server.rs — Local web dashboard server"]

  server --> main_go["cmd/main.go — Entry point"]
  server --> internal["internal/"]
  internal --> hub_go["signaling/hub.go — Session matchmaking"]
  internal --> cfg_go["config/config.go — Server configuration"]

  docs --> roadmap_md["ROADMAP.md — Detailed version roadmap"]
  docs --> srs_md["SRS.md — Software requirements spec"]
  docs --> contrib_md["CONTRIBUTING.md — Contribution guide"]
  docs --> sidecar_md["SIDECAR.md — REST/WebSocket reference"]

  ghw --> ci_yml["ci.yml — Build + lint on every push"]
  ghw --> rel_yml["release.yml — Cross-platform binaries on tag"]
```

---

## Contributing

Read [CONTRIBUTING.md](docs/CONTRIBUTING.md) first.

**What's needed right now:**
- Shell UX polish and Windows/macOS/Linux test matrix
- Symmetric NAT edge case testing and reports
- Windows testing (especially port forwarding)
- ARM / Raspberry Pi testing
- Dashboard UX polish and offline behavior testing

**Philosophy rules — non-negotiable:**
- No central data storage
- No account requirement
- No complexity without a real use case
- Zero-knowledge server model stays intact

---

## License

[GNU AGPL v3.0](LICENSE) (`AGPL-3.0-only`). You can use, change and sell Punch, but if you distribute a
modified version, or let people use one over a network, you must offer them its source under the same licence.

---

<div align="center">

<br/>

```
zero knowledge · zero profit · zero compromise
```

<br/>

Built by **[Syed Mannan Saood](https://github.com/MannanSaood)** — Bengaluru, India

<br/>

*If Punch saved you from another Tailscale subscription, consider starring the repo.*

</div>
