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
| `--log` | Record chats (times and byte counts) in `~/.punch/logs/sessions.json` | off |
| `-v, --verbose` | Debug output | off |

---

## Codes

`punch send`, `punch pipe send`, `punch forward expose` and `punch generate` print a
code such as `7421-K7M-Q2X`. Enter it on the other device. Capital letters and dashes do not matter.

- The code works while the command that printed it is running.
- It works once. With `--uses N`, N sessions can use it, one after another.
- A session that breaks off because the connection was lost does not use it up:
  leave the first command running and repeat the second one.
- After five wrong attempts it is cancelled.
- With the wrong command, Punch says which one the code is for. That does not use it up either.

---

## `punch generate` and `punch connect <code>` — Chat

```bash
punch generate                   # one guest
punch generate --uses 3          # three guests, one after another
punch connect 7421-K7M-Q2X
```

Type a line and press Enter to send it. Lines from the other device start with `<`.
Ctrl+C leaves. Punch says whether the connection is direct or goes through an encrypted relay.

---

## `punch send <file>...` — Send files

```bash
punch send video.mp4
punch send /path/to/archive.zip
punch send setup.exe                 # receiver sees HIGH RISK warning
punch send a.jpg b.jpg notes.pdf     # several files, one code
punch send a.jpg --to "My laptop"    # to a paired device, without a code
```

**What happens:**
1. File checksummed (SHA256)
2. Split into dynamic chunks (1MB → 64MB based on file size)
3. Code displayed; only a device with that code can connect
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
code, one after another.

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

## `punch forward expose <port>` — Share a local port

```bash
punch forward expose 8096                  # TCP
punch forward expose 8096 --udp            # TCP and UDP
punch forward expose 8096 --uses 10        # ten sessions, one after another
```

Only the device that is paired with the code can connect, and only to this port.
Leave the command running; Ctrl+C stops sharing at once.

The service does not have to be running yet. It is looked for on `127.0.0.1` and `[::1]`.

---

## `punch forward connect <code>` — Use the shared port

```bash
punch forward connect 5530-M4T-9WD                 # picks a free local port
punch forward connect 5530-M4T-9WD --local 8096    # a specific local port
```

Punch shows the offered port and asks before connecting. Then it prints the local address:

```
Ready: 127.0.0.1:54231 is the other device's port 8096 (TCP).
```

Only programs on this device can use it. Ctrl+C disconnects.

**UDP:** the host decides whether UDP is included. Packets have to fit into one
packet of the connection, about 1,200 bytes; larger ones are dropped. Replies go to the
first local program that sent a packet, so use separate sessions for separate programs.

---

## Paired devices

`punch pair`, `punch devices`, `punch listen`, `punch shell`, `punch chat` and `punch stop` are described in
[Paired devices and remote terminals](docs/PAIRED_DEVICES.md).

---

## `punch doctor` — Check this network

```bash
punch doctor
```

Tells you whether UDP, IPv6 and port mapping work, what kind of router you have, and what to change if direct connections are unlikely. It also sums up your recent sessions with other networks. It asks the relays how they see this device, and your router whether it opens a port. Nothing else is sent, and your public address is not shown.

A hard router (often called symmetric NAT) uses another port for every destination, so the other device cannot be told where to send. Punch then guesses: one device opens up to 256 ports and the other tries about 2,300, which takes some seconds. Between two hard routers this is hopeless, and only IPv6 or an opened port helps.

It only sees this side. Run it on both devices when a session stays on a relay.

---

## Direct connections

Punch looks for a direct path from the first moment and keeps looking while a relay carries the session. Before a file of 4 MB or more, or a pipe, it waits up to 12 seconds for one and says "Trying a direct connection...".

**Connect directly or not at all:**

```bash
punch --direct-only send big-file.iso
```

It is enough if one of the two devices asks for this. If there is no direct path within 25 seconds, the session is refused; if the path is lost later, the session ends. A relay may still help the two devices to find each other, so encrypted connection messages can pass through it, but none of your data is sent before the path is direct. If the path is lost, a few encrypted packets can take the relay before Punch notices.

**A port you have forwarded yourself:**

```bash
PUNCH_UDP_PORT=45678 punch send big-file.iso                  # Linux, macOS
$env:PUNCH_UDP_PORT = "45678"; punch send big-file.iso        # Windows
```

Forward that UDP port to this device in your router. This works even between two hard routers, but only if your provider gives you a public address of your own.

**Guessing ports can look like a port scan** to a firewall, because it sends about 2,300 small packets to one address. It only happens after pairing, only towards the paired device's public address, and only when one of the two routers is hard.

---

## `punch dashboard` — Local web UI

```bash
punch dashboard
# Opens http://localhost:7777
```

Svelte UI with live WebSocket updates: sessions, transfers and forwarded ports. Reads local `~/.punch` data only — no external requests. Release downloads include it. When building from source, run `npm ci` in `dashboard` first; `cargo build` then builds and includes it.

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

### Watch your Jellyfin from another place
```bash
# At home — ten evenings with one code; keep it running
punch forward expose 8096 --uses 10

# Elsewhere
punch forward connect <code> --local 8096
# Open http://localhost:8096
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
```

---

## Local Files

| Path | Contents | Always? |
|------|----------|---------|
| `~/.punch/logs/sessions.json` | Connections | Only `--log` |
| `~/.punch/logs/transfers.json` | Accept/reject decisions | **Always** |
| `~/.punch/logs/forward.json` | Port forward sessions | On forward |
| `~/.punch/logs/terminal.json` | Who had a terminal here | **Always** |
| `~/.punch/devices.*` | Paired devices and their key | Once you pair |
| `~/.punch/logs/connections.json` | How each session connected. No addresses | **Always** |
| `<dest>/<file>.punch_partial` | In-progress file | During transfer |
| `<dest>/<file>.punch_state` | Chunk state for resume | During transfer |

Set `PUNCH_HOME` to use another folder instead of `~/.punch`. Codes are never stored.
