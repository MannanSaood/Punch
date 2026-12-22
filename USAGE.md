<p align="center">
  <a href="README.md"><img src="docs/assets/punch-logo.svg" width="520" alt="Punch"></a>
</p>

# Punch — Complete Usage Guide
**v0.10.0** · [Back to README](README.md)

---

## Global Flags

These work with every command:

| Flag | Description | Default |
|------|-------------|---------|
| `--server <url>` | Signalling server URL | `wss://129.159.21.6.nip.io` |
| `--log` | Log session to `~/.punch/logs/sessions.json` | off |
| `-v, --verbose` | Debug output | off |

---

## `punch generate` — Create a connection code

```bash
punch generate                   # T-No: single use
punch generate --uses 10         # Q-No: 10 uses
punch generate --permanent       # P-No: permanent, needs verify
punch generate --server ws://localhost:8080
```

| Token | What it means |
|-------|--------------|
| **T-No** | Expires immediately after one session. Nothing stored. |
| **Q-No** | Decrements per connection. Stored in `~/.punch/tokens.json`. |
| **P-No** | Permanent. Blocked until `punch verify <code>`. |

---

## `punch listen <code>` — Reconnect without burning a use

Reuses an existing Q-No or P-No token. The token use is only consumed once a peer actually connects.

```bash
punch listen 7731
punch listen 7731 --server ws://localhost:8080
```

**Home server pattern:**
```bash
# First time only
punch generate --uses 100    # → Q-No: 7731
punch verify 7731

# Every subsequent reconnect
punch listen 7731
```

---

## `punch connect <code>` — Connect to a peer

```bash
punch connect 4829
punch connect 4829 --log
```

After a direct or relay session is up, `connect` keeps the link open for **line chat** (type a message and press Enter; peer lines show as `< …`). Use this session for follow-on commands in other terminals (`punch send`, `punch receive`, `punch forward`, `punch shell`) — they reuse the same token and signalling path. With `punch dashboard` running, connect sessions appear live in the UI.

**Connection states:**
```
Punching...                           → hole punch attempt
Punched! Direct connection.           → p2p, server gone
Couldn't punch. Relaying...         → relay fallback
Connected via encrypted relay.        → E2E encrypted via relay.iroh.network
Keys exchanged. End-to-end encrypted.
```

---

## `punch send <file>` — Send a file

```bash
punch send video.mp4
punch send /path/to/archive.zip
punch send setup.exe                 # receiver sees HIGH RISK warning
```

**What happens:**
1. File checksummed (SHA256)
2. Split into dynamic chunks (1MB → 64MB based on file size)
3. Code such as `7421-K7M-Q2X` displayed; only a device with that code can connect
4. Receiver sees full consent prompt before anything transfers
5. File streams peer-to-peer over 8 parallel Iroh QUIC streams
6. SHA256 verified per chunk and whole file
7. The sender reports success once the receiver confirms the verified file

**Chunk sizing:**

| File size | Chunk size |
|-----------|------------|
| < 100 MB | 1 MB |
| 100 MB – 1 GB | 4 MB |
| 1 GB – 10 GB | 16 MB |
| > 10 GB | 64 MB |

**If the transfer drops:** leave `punch send` running and run the same
`punch receive` command again. It continues where it stopped, and an interrupted
transfer does not use the code up. If the sender has stopped, send the file again
and use the new code; the receiver still keeps what it already has.

**Several receivers:** `punch send <file> --uses 3` lets three receivers use the
code, one after another. Permanent codes are not available for files.

After five wrong attempts the code is cancelled.

---

## `punch receive <code>` — Receive a file

### Save to current directory
```bash
punch receive 7421-K7M-Q2X
# Check where you are first: pwd (Linux/macOS) or cd (Windows)
```

### Save to specific location
```bash
# Windows
punch receive 7421-K7M-Q2X --dest "C:\Users\DELL\Downloads"
punch receive 7421-K7M-Q2X -d "D:\Projects"

# Linux / macOS
punch receive 7421-K7M-Q2X --dest ~/Downloads
punch receive 7421-K7M-Q2X -d /tmp
```

**Consent prompt (always shown):**
```
──────────────────────────────────────────────────
  Incoming file transfer request
──────────────────────────────────────────────────
  File:        setup.exe
  Size:        42.0 MB
  Type:        .exe
  Risk:        HIGH RISK
  Info:        Executable — can run code on your system
  Checksum:    a3f912bc77de1234...
  Fingerprint: a3f9-12bc-77de
──────────────────────────────────────────────────
  Accept? (yes/no):
```

30 second timeout. No response = auto-rejected.

**Risk levels:**

| Level | Extensions |
|-------|-----------|
| HIGH | `.exe .bat .sh .ps1 .dll .app .dmg .pkg .vbs` |
| MEDIUM | `.zip .tar .gz .rar .7z .apk .jar` |
| LOW | `.pdf .jpg .mp4 .txt .docx` and most others |

**Acceptance always logged** to `~/.punch/logs/transfers.json`.

**Resume:** same command, Punch detects partial file automatically.

---

## `punch forward expose <port>` — Expose a local port

```bash
punch forward expose 8096                  # TCP, T-No token
punch forward expose 8096 --udp           # TCP + UDP
punch forward expose 8096 --uses 10       # Q-No: 10 sessions
punch forward expose 8096 --permanent     # P-No: always accessible
punch forward expose 3000 --server ws://localhost:8080
```

**What you see:**
```
T-No: 9182
Type: T-No
Protocol: TCP
Port: 8096

Starting Iroh endpoint... done
Node ID: ki6htfv...
Session fingerprint: 3a7f-12bc-88de
   Ask connector to verify this fingerprint.

Waiting for connector...

Connector connected — forwarding port 8096 (TCP)
   Session: 3a7f-12bc-88de
   Press Ctrl+C to stop.

  → TCP stream opened (1 active)
  → TCP stream opened (2 active)
  ← TCP stream closed (1 active)
```

---

## `punch forward connect <code>` — Connect to a forwarded port

```bash
punch forward connect 9182                 # auto-assign local port
punch forward connect 9182 --local 8096   # specific local port
punch forward connect 9182 --udp          # enable UDP
```

**Consent prompt:**
```
─────────────────────────────────────────
  Incoming port forward request
─────────────────────────────────────────
  Remote port:  8096 (TCP)
  Token type:   T-No
  Fingerprint:  3a7f-12bc-88de
─────────────────────────────────────────
  Verify fingerprint with exposer.
  Connect? (yes/no):
```

**After connecting:**
```
Connected (Iroh QUIC — direct or relay, automatic)
Forwarding:
   TCP: localhost:54231 → remote:8096
   Fingerprint: 3a7f-12bc-88de
   Press Ctrl+C to disconnect.
```

Open `http://localhost:54231` in your browser (or whatever port was assigned).

---

## `punch shell` — Remote terminal over Iroh QUIC

Traffic is **peer-to-peer** (same Iroh stack as file transfer and port forward). The signalling server only relays the shell **handshake** (like forward). Punch never launches the host system shell directly. The host must configure a trusted OS/container sandbox broker in `~/.punch/shell_config.json`; without one, remote shell requests fail closed. The broker command is attached to the PTY, and commands are submitted one line at a time for additional approval and audit policy.

```json
"sandbox_broker": {
  "program": "/absolute/path/to/audited-sandbox-launcher",
  "args": ["--workspace", "path/to/approved/workspace"],
  "display_name": "restricted workspace shell"
}
```

The broker must establish filesystem, process, and network confinement before starting its shell. `blocked_commands` remains defense-in-depth and is not treated as the isolation boundary.

Use an absolute broker executable path (for example, `C:\\trusted\\sandbox-launcher.exe` on Windows). Punch clears inherited environment variables before launching it, retaining only terminal/session markers and minimal platform runtime variables. Supply required workspace configuration through the trusted broker arguments. Shell audit logs and dashboard events retain command dispositions and counts, with command text redacted.

### Host (Device B — the machine whose shell is shared)

```bash
punch shell host
punch shell host --uses 10              # Q-No token
punch shell host --permanent            # P-No (run punch verify first)
punch shell host --server ws://localhost:8080
```

1. Prints **T-No / Q-No / P-No** code — share with the client.  
2. Waits for an Iroh connection, then prompts: **Allow shell access?** / **Keep shell alive if client disconnects?**  
3. After approval, shows a live **command monitor**; **Ctrl+K** kills the session on the host.

### Client (Device A)

```bash
punch shell connect 4829
punch shell connect 4829 --server ws://localhost:8080
```

1. Loads host fingerprint from signalling; **verify** it matches the host console.  
2. Waits for host approval, then attaches to the remote shell. Submit commands with Enter; terminal editing control sequences are rejected. **Ctrl+C** exits the client.

### Notes

- **Order:** start **host** (or at least be past signalling so the client can get the handshake), then **connect** from the client.  
- **`-v` / `--verbose`:** extra tracing (e.g. stream setup) for debugging.  
- Host-side **blocklist / suspicious patterns** and session logs are configured under `~/.punch/` (see `shell_config`); session history is appended to **`~/.punch/logs/shell_sessions.json`** when the session ends.

---

## `punch verify <code>` — Activate a P-No token

```bash
punch verify 7731
# Confirm? (yes/no): yes
# Token 7731 verified.
```

---

## `punch revoke <code>` — Kill a token

```bash
punch revoke 7731
# Token 7731 revoked.
```

---

## `punch tokens` — List active tokens

```bash
punch tokens

# Output:
# Code     Type         Status                         Created
# ────────────────────────────────────────────────────────────
# 7731     Q-No         Quantised (7 uses remaining)   2026-05-01 14:22
# 9812     P-No         Permanent (verified)           2026-05-01 10:30
```

---

## `punch dashboard` — Local web UI

```bash
punch dashboard
# Opens http://localhost:7777
```

Svelte UI with live WebSocket updates: active sessions, transfers (with progress), forwards, shell commands, and token status. Reads local `~/.punch` data only — no external requests. Build the UI once with `cd dashboard && npm install && npm run build` (or let `cargo build` run it when npm is available).

---

## `punch sidecar` — Local integration API

```bash
punch sidecar
# HTTP: http://127.0.0.1:7778
# Prints a per-process bearer token required by every request.

punch sidecar --port 9000 --server wss://signal.example.com
# Equivalent global-option form:
punch --server wss://signal.example.com sidecar --port 9000
```

The sidecar exposes authenticated localhost-only REST operations and a WebSocket event stream for non-interactive integrations. A separate `punch-sidecar` release binary provides the same service. See [docs/SIDECAR.md](docs/SIDECAR.md) for the complete verified routes, schemas, status codes, streaming behavior, security boundary, and curl/Python/Node.js/Go examples.

---

## Common Workflows

### Share a dev server with a teammate
```bash
# You (Device A)
punch forward expose 3000
# Share code → teammate

# Teammate (Device B)
punch forward connect <code>
# → Access http://localhost:<auto-port>
```

### Send a large file reliably
```bash
punch send bigfile.iso
# If it drops: leave this running and repeat the receive command; it resumes
```

### Access Jellyfin from anywhere
```bash
# Home server
punch generate --permanent
# P-No: 7731
punch verify 7731

# Every day
punch listen 7731

# From anywhere
punch forward connect 7731 --local 8096
# Open http://localhost:8096
```

### Remote shell (support / server access)
```bash
# Machine you’re helping (host)
punch shell host --server ws://localhost:8080
# Share code + fingerprint out of band

# Your laptop (client)
punch shell connect <code> --server ws://localhost:8080
```

### Self-hosted everything
```bash
# Run your own server
cd server && go run cmd/main.go

# All commands work with --server
punch generate --server ws://localhost:8080
punch connect <code> --server ws://localhost:8080
punch send file.zip --server ws://localhost:8080
punch forward expose 8096 --server ws://localhost:8080
punch shell host --server ws://localhost:8080
punch shell connect <code> --server ws://localhost:8080
```

---

## Local Files

| Path | Contents | Always? |
|------|----------|---------|
| `~/.punch/tokens.json` | Q-No + P-No state | On create |
| `~/.punch/logs/sessions.json` | Connections | Only `--log` |
| `~/.punch/logs/transfers.json` | Accept/reject decisions | **Always** |
| `~/.punch/logs/forward.json` | Port forward sessions | On forward |
| `~/.punch/logs/shell_sessions.json` | Shell session log (host) | When shell session ends |
| `<dest>/<file>.punch_partial` | In-progress file | During transfer |
| `<dest>/<file>.punch_state` | Chunk state for resume | During transfer |

UDP forwarding associates each tunnel with its first local sender address. Additional local UDP senders are ignored for that tunnel so replies cannot be redirected to whichever sender transmitted last. Start separate tunnels for independent UDP clients.

Token redemption fails closed when local token state is missing, corrupt, revoked, or exhausted. T-No registration and single-use tracking stay in the generating process; Q-No/P-No updates are serialized across local processes. A code collision is rejected and requires generating a fresh code.
