<p align="center">
  <img src="docs/assets/punch-logo.svg" width="720" alt="Punch — direct, temporary, encrypted connections">
</p>

<p align="center">
  <strong>Punches through networks. Connects two devices. Gets out of the way.</strong>
</p>

<p align="center">
  Send files between computers without an account, and share a local port with one other device.<br>
  No VPN · No account · No public URL · No permanent network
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
  <a href="USAGE.md"><b>CLI Reference</b></a> ·
  <a href="docs/SIDECAR.md"><b>Sidecar API</b></a> ·
  <a href="#how-it-works"><b>Architecture</b></a> ·
  <a href="docs/CONTRIBUTING.md"><b>Contributing</b></a> ·
  <a href="https://github.com/MannanSaood/Punch/releases"><b>Releases</b></a> ·
  <a href="https://punchnet.vercel.app"><b>Website</b></a>
</p>

---

**One code. Two devices. A direct path when the network allows it, an encrypted
fallback when it does not, and no permanent network left behind.** Punch does P2P
file transfer and P2P port forwarding from the command line. It is a small Rust
CLI and embeddable library backed by a stateless Go matchmaker. The server
introduces the devices; your data does not pass through it.

```console
$ punch send invoice.pdf
Code: 7421-K7M-Q2X

$ punch receive 7421-K7M-Q2X
```

> Punch is built for temporary access: send a file, share a port, chat, or
> stream bytes—then let the connection disappear.

## Why Punch

You want to send a file, or let someone use a program running on your machine, once.
Punch connects device A to device B for that job, directly if the networks allow it, and then disappears.

There are other good tools, and some fit better, depending on what you need:

| Tool | Made for | Account | Choose it instead of Punch when |
|------|----------|---------|---------------------------------|
| [croc](https://github.com/schollz/croc#readme) | Files and folders | No | the other side has only a browser |
| [magic-wormhole](https://magic-wormhole.readthedocs.io/en/latest/welcome.html) | Files, folders and text | No | you want a package your Linux distribution already has |
| [ngrok](https://ngrok.com/docs/start) | Putting a service online | [Yes](https://ngrok.com/docs/errors/err_ngrok_4018) | you need a public address, for webhooks or for visitors with only a browser |
| [Tailscale](https://tailscale.com/docs/how-to/quickstart) | A private network of your devices | [Yes](https://tailscale.com/docs/how-to/quickstart) | you want permanent access, many devices, or access rules |
| Router port forwarding | A permanent public port | No | you control the router and want no extra program |
| SSH tunnels | Reaching ports through SSH | No | you already have a server that both sides can reach |

Punch is the croc or magic-wormhole alternative that also shares ports, and a way to share localhost
without ngrok when exactly one other device should reach it.

**About encryption:** croc, magic-wormhole, Tailscale and Punch encrypt from device to device. With ngrok's HTTPS
addresses, encryption [ends at ngrok's cloud service](https://ngrok.com/docs/gateway/domains/tls-termination), which
encrypts the traffic again on its way to you. Its TLS addresses can be encrypted end to end.

**Limits of Punch:** it has not been audited by an outside party. It falls back to an encrypted relay when a
direct connection is impossible. Both sides have to install it.

The [full comparison](https://punchnet.vercel.app/compare) lists the sources. They were checked in December 2026.

---

## What's Inside

| Feature | Command |
|---------|---------|
| File transfer, resumable | `punch send` / `punch receive` |
| Port forwarding, TCP and UDP | `punch forward expose` / `punch forward connect` |
| Data piping | `punch pipe send` / `punch pipe receive` |
| Chat | `punch generate` / `punch connect` |
| Devices that know each other, without codes | `punch pair` / `punch listen` |
| Terminal on your own computer, off by default | `punch shell` |
| Check this network | `punch doctor` |
| Local dashboard | `punch dashboard` |
| Rust library | `punch-core` crate |
| Local HTTP API | `punch sidecar` or `punch-sidecar` |

Every feature uses the same pairing and one encrypted connection. It is direct
when the network allows it and goes through an encrypted relay when it does not.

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

**Check the download.** From v0.10.0 on, each release has a `SHA256SUMS` file, and the
[GitHub CLI](https://cli.github.com) can prove that a file was built from this repository:
```bash
gh attestation verify punch-linux-x86_64 --repo MannanSaood/Punch
```

### Build from Source

You need [Rust](https://rustup.rs), and [Node.js](https://nodejs.org) 22.12 or newer for the dashboard.
Without Node.js everything except `punch dashboard` works.

```bash
git clone https://github.com/MannanSaood/Punch.git
cd Punch
./install.sh        # Linux and macOS
```
```powershell
powershell -ExecutionPolicy Bypass -File install.ps1   # Windows
```

This installs the `punch` command, which includes the sidecar (`punch sidecar`).

> **Note:** Mobile and corporate networks often make direct connections hard. Punch keeps trying and uses an encrypted relay in the meantime, unless you add `--direct-only`. `punch doctor` says how your network behaves and what would help.

---

## Quick Start

### Send a file (with safety checks)
```bash
# Device A
punch send invoice.pdf
# Code: 7421-K7M-Q2X — share this with Device B

# Device B
punch receive 7421-K7M-Q2X --dest ~/Downloads
# Shows: filename, size, risk level, fingerprint
# Accept? (yes/no): yes
# Saved and verified: ~/Downloads/invoice.pdf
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

### Use a port of another device (Jellyfin, dev server, anything)
```bash
# Device A — where the service runs
punch forward expose 8096
# Code: 5530-M4T-9WD — share this with Device B

# Device B
punch forward connect 5530-M4T-9WD
# The other device offers its port 8096 (TCP).
# Connect? (yes/no): yes
# Ready: 127.0.0.1:54231 is the other device's port 8096 (TCP).
```

### Chat
```bash
punch generate                  # Device A
punch connect <code>            # Device B
```

---

## Codes

A code such as `7421-K7M-Q2X` has two parts. The four digits are a slot on the
server, which introduces the two devices. The six letters and digits are a secret
that never reaches the server: each device proves to the other that it knows it,
and the connection keys are checked against it.

- A code works while the command that made it is running, and then never again.
- It works once. `--uses 5` allows five sessions, one after another.
- A session that breaks off because the connection was lost does not count.
- After five wrong attempts the code is cancelled.
- Once a device is paired, the host accepts that device only.

There are no permanent codes. For two devices that connect often, pair them.

---

## Paired Devices

```bash
punch pair                                  # Device A shows a code
punch pair <code>                           # Device B enters it; both compare four words

punch devices allow "Device B" files        # on A: what B may do here. At first, nothing
punch listen                                # on A: be reachable while this runs
punch send photo.jpg --to "Device A"        # on B
```

A paired device can also get a terminal, `punch shell "Device A"`. That is full control of the
account, so it is off until you turn it on, asks every time, and is refused to root and
administrators. Read [Paired devices and remote terminals](docs/PAIRED_DEVICES.md) first.

---

## File Transfer

Files travel over the encrypted connection between the two devices. The signalling server never sees a byte of your data.

```
< 100 MB   →  1 MB  chunks  (~100 chunks)
100 MB–1 GB →  4 MB  chunks  (~250 chunks)
1 GB–10 GB  → 16 MB  chunks  (~625 chunks)
> 10 GB     → 64 MB  chunks  (manageable state)
```

**Every transfer has:**
- 8 parallel QUIC streams (IDM-style)
- SHA-512 per chunk, and of the whole file again after it was saved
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
punch send a.jpg b.jpg c.pdf      # several files, one question
punch send holiday/               # a whole folder

punch send video.mp4 --uses 3     # three receivers can use the code

punch receive <code>              # saves to current directory
punch receive <code> --dest ~/Downloads
punch receive <code> -d "C:\Users\UserName\Downloads"
```

---

## Port Forwarding

The other device can use one port of yours: Jellyfin, a dev server, SSH, a
database, a game server. Nothing else on your device is reachable.

```bash
# Device A — where the service runs
punch forward expose 8096                   # TCP
punch forward expose 25565 --udp            # TCP and UDP
punch forward expose 3000 --uses 5          # five sessions with one code

# Device B — where you want to use it
punch forward connect <code>                # picks a free local port
punch forward connect <code> --local 8096   # a specific local port
```

- The local port is open to programs on Device B only, not to its network.
- Up to 50 TCP connections at a time.
- UDP packets have to fit into one packet of the connection, about 1,200 bytes.
  Larger ones are dropped.
- Sessions are recorded in `~/.punch/logs/forward.json` on both devices.

### Pipe raw data (stdin/stdout)
Stream logs, database dumps, or raw text directly between terminals.
```bash
# Device A — stream a local file or command output
cat database.sql | punch pipe send
# Code: 7421-K7M-Q2X — share this with Device B

# Device B — receive the stream and save/pipe it
punch pipe receive 7421-K7M-Q2X > backup.sql
```

---

## Security Model

- **Pairing:** the devices prove to each other that they know the code (SPAKE2). A
  server or a third party in the middle gets five guesses at about a billion
  combinations before the code is gone.
- **Encryption:** traffic is encrypted between the two devices with TLS 1.3 over
  QUIC, using the keys verified during pairing. A relay forwards bytes it cannot read.
- **Access:** the host accepts the paired device only, for the one thing the code was made for.
- **Consent:** receiving a file and using a port ask first. File types that can run code are marked.
- **Paired devices:** each has a key that stays on it. Nothing is allowed until you allow it, and removing a device works at once.
- **Integrity:** every file is checked with SHA-512 while it arrives, and read once more from the disk before it counts as delivered.

**What the server sees:** the slot number, the network addresses of the two devices,
when they connected, and encrypted pairing messages. It keeps nothing on disk. It does
not see the secret part of the code, file names, contents, or ports. A dishonest server can
refuse to connect you, but it cannot take part in the connection.

**What a relay sees:** the network addresses, the devices' temporary public keys, and how much
data passes and when.

**What the other device sees:** your network addresses, as soon as it has the right code. That is
what makes a direct connection possible, so direct does not mean anonymous.

Punch has not been audited by an outside party yet.

---

## How It Works

```mermaid
flowchart TB
  S1["1. Device A asks the server for a slot and shows the code"]
  S2["2. Device B enters the code; the server connects the two"]
  S3["3. Both prove that they know the secret part, and exchange connection keys over that channel"]
  S4["4. They connect over QUIC: directly if possible, otherwise through a relay"]
  S5["5. Each checks that the other has the key from step 3"]
  S1 --> S2 --> S3 --> S4 --> S5
```

---

## Self-Hosting

The signalling server is tiny (stateless Go binary) and easy to self-host. You don't have to trust anyone's infrastructure.

```bash
# Docker (recommended; the image is for 64-bit x86)
docker run -p 8080:8080 \
  -e PUNCH_MAX_SESSIONS=1000 \
  ghcr.io/mannansaood/punch

# From source
cd server && go run cmd/main.go

# Point the CLI at your server
punch --server wss://your-server.com send video.mp4
```

Use `wss://` outside your own machine. Pairing stays safe without it, but others on the network can see slot numbers.

**Environment variables:**

| Variable | Default | Description |
|----------|---------|-------------|
| `PUNCH_PORT` | `8080` | Listening port |
| `PUNCH_MAX_SESSIONS` | `1000` | Max concurrent sessions |
| `PUNCH_TRUST_PROXY` | `false` | Take client addresses for rate limiting from `X-Forwarded-For`. Turn this on when a reverse proxy is the only way to reach the server; otherwise all its users share one limit |

The CLI, the sidecar and the library read these variables:

| Variable | Description |
|----------|-------------|
| `PUNCH_RELAY` | Your own relay URLs, separated by commas, instead of Iroh's public relays. `disabled` uses none, and then most connections between different networks fail, because devices no longer learn their public address |
| `PUNCH_DIRECT_ONLY` | `1` is the same as `--direct-only` |
| `PUNCH_UDP_PORT` | A fixed UDP port, if you have forwarded one to this device in your router. Only one session at a time can use it |
| `PUNCH_HOME` | Folder for logs and paired devices, instead of `~/.punch` |
| `PUNCH_KEY_STORE` | Where the key for paired devices is kept: `system` or `file`. Without it, the system decides |

**Public server:** `wss://129.159.21.6.nip.io` (Oracle VM; default for the CLI — override with --server)

---

## Local Data

Everything Punch stores lives on your device. Zero central storage.

| Path | Contents | When written |
|------|----------|-------------|
| `~/.punch/logs/sessions.json` | Chats: times and byte counts, no messages | Only with `--log` |
| `~/.punch/logs/transfers.json` | Accepted and rejected files | **Always** (safety record) |
| `~/.punch/logs/forward.json` | Port forwarding sessions | **Always** |
| `~/.punch/logs/connections.json` | How each session connected: direct or relayed, how fast, and why. No addresses | **Always** |

| `~/.punch/logs/terminal.json` | Who had a terminal here, when and how long. Nothing that was typed | **Always** |
| `~/.punch/devices.*` | Paired devices, encrypted, and [where the key is](docs/PAIRED_DEVICES.md#where-it-is-kept) | Once you pair |

Codes are never stored.

---

## All Commands

```bash
punch send <file or folder>... [--uses N]
punch receive <code> [--dest <folder>]

punch forward expose <port> [--udp] [--uses N]
punch forward connect <code> [--local <port>]

punch pipe send
punch pipe receive <code>

punch generate [--uses N]              # start a chat
punch connect <code>                   # join it

punch pair [<code>]                    # get to know another device
punch devices                          # who is paired, and what each may do
punch listen                           # let paired devices reach this one
punch send <file>... --to <device>
punch chat <device>
punch forward use <device> <port>
punch shell <device>
punch stop                             # end terminals here

punch doctor                           # can this network connect directly?
punch dashboard                        # local web dashboard
punch sidecar                          # local HTTP API on 127.0.0.1:7778

punch --server <url> <command>         # your own signalling server
punch --direct-only <command>          # connect directly or not at all
punch --log <command>                  # record chats
punch --verbose <command>              # debug output
```

Full reference: [USAGE.md](USAGE.md)

---

## Roadmap

See [ROADMAP.md](docs/ROADMAP.md).

---

## Project Structure

```
core/punch-cli/       command line
core/punch-core/      library: pairing, connection, files, ports, pipes, chat
core/punch-sidecar/   local HTTP and WebSocket API
server/               signalling server (Go)
dashboard/            local dashboard (Svelte)
core/punch-app/       what the apps do, without windows
apps/punch-app/       desktop and Android apps (Tauri), not finished
deploy/               server deployment
docs/                 roadmap, requirements, sidecar API, contributing
```

---

## Contributing

Read [CONTRIBUTING.md](docs/CONTRIBUTING.md) first.

**What's needed right now:**
- An outside review of the pairing
- Symmetric NAT edge case testing and reports
- Windows testing (especially port forwarding)
- ARM / Raspberry Pi testing
- Dashboard UX polish and offline behavior testing

**Philosophy rules — non-negotiable:**
- No central data storage
- No account requirement
- No complexity without a real use case
- The server never learns anything that would let it join or read a connection

---

## License

[GNU AGPL v3.0](LICENSE) (`AGPL-3.0-only`). You can use, change and sell Punch, but if you distribute a
modified version, or let people use one over a network, you must offer them its source under the same licence.

---

<div align="center">

<br/>

```
no accounts · no profit · no permanent network
```

<br/>

Built by **[Syed Mannan Saood](https://github.com/MannanSaood)** — Bengaluru, India

<br/>

*If Punch saved you some setup, consider starring the repo.*

</div>
