<p align="center">
  <a href="../README.md"><img src="assets/punch-logo.svg" width="520" alt="Punch"></a>
</p>

# Contributing to Punch

Thanks for wanting to contribute. Punch is open source and zero-profit — contributions keep it alive.

---

## Before You Start

Read the [README](../README.md), [USAGE guide](../USAGE.md), and [ROADMAP](ROADMAP.md) first.
Understand what Punch is before adding to it.

**The core philosophy:** simple, private, ephemeral.
If a contribution makes Punch more complex without a strong reason, it probably doesn't belong in v1.

---

## Setting Up

```bash
git clone https://github.com/MannanSaood/Punch.git
cd Punch

# Server (Go)
cd server && go mod download

# Dashboard (Node.js 22.12 or newer; optional)
cd dashboard && npm ci

# Core CLI (Rust; rustup picks the version in core/rust-toolchain.toml)
cd core && cargo build --locked
```

## Running Locally

```bash
# Terminal 1 — start the signalling server
cd server && go run cmd/main.go

# Terminal 2 — generate a code
cd core && cargo run -- generate --server ws://localhost:8080

# Terminal 3 — connect
cd core && cargo run -- connect <code> --server ws://localhost:8080

# File transfer test
cd core && cargo run -- send testfile.txt --server ws://localhost:8080
cd core && cargo run -- receive <code> --dest /tmp --server ws://localhost:8080
```

---

## Project Structure

```
punch/
├── core/
│   ├── punch-cli/src/          # Command line
│   ├── punch-sidecar/src/      # Local HTTP and WebSocket API
│   ├── punch-app/src/          # What the apps do, without windows
│   └── punch-core/src/
│       ├── lib.rs, api.rs      # Public API
│       └── internal/
│           ├── code.rs         # Codes
│           ├── pairing.rs      # Proving that both devices know the code
│           ├── rendezvous.rs   # Talking to the signalling server
│           ├── peer.rs         # Connection between paired devices
│           ├── transfer.rs, forward.rs, pipe.rs, chat.rs
│           └── safety.rs       # Risk classification of files
├── server/
│   ├── cmd/main.go
│   └── internal/signaling/rooms.go
├── dashboard/
└── apps/punch-app/             # Desktop and Android apps, see docs/apps/APP_CONTRACT.md
```

---

## What to Work On

Check the [ROADMAP](ROADMAP.md) for the current milestone.
Focus on what's in the next version — don't skip ahead.

**Actively needed:**
- An outside review of the pairing
- v0.10 Sidecar API testing, compatibility, and documentation
- Windows build testing and bug reports
- ARM (Raspberry Pi) testing

**Good first contributions:**
- Improve error messages for common failure cases
- Add more file extension risk classifications in `safety.rs`
- Write integration tests for file transfer
- Test with different NAT configurations and report findings

---

## Code Style

**Go:**
- `gofmt` before committing
- Keep functions small and single-purpose
- Comment the *why* not the *what*
- No external dependencies without discussion

**Rust:**
- `rustfmt` before committing
- `cargo clippy -- -D warnings` must pass
- Use `?` for error propagation
- Prefer `async/await` over raw futures
- No `unwrap()` in production paths — use `?` or handle explicitly

**General:**
- One PR per concern
- Include a test if the change has testable behaviour
- Update relevant docs if behaviour changes
- Reference the ROADMAP milestone your PR addresses

---

## Philosophy Rules for PRs

These are non-negotiable:

| Rule | Reason |
|------|--------|
| No central data storage | What people send is nobody else's business |
| No account requirement | Ephemeral by design |
| No complexity without use case | Keep it simple |
| The server never learns anything that would let it join or read a connection | Core guarantee |
| No external runtime dependencies in CLI | Single binary distribution |

---

## Opening a PR

1. Fork the repo
2. Create a branch: `git checkout -b feat/your-feature`
3. Make your changes
4. Run `cargo clippy -- -D warnings` and `go vet ./...`
5. Commit: `git commit -m "feat: description"`
6. Push and open a PR against `main`

---

## Commit Convention

```
feat: add something new
fix: fix a bug
docs: documentation only
refactor: code change, no behaviour change
test: add or update tests
ci: CI/CD changes
```

---

## Reporting Issues

Include:
- OS and version
- Punch version (`punch --version`)
- Network type (WiFi / mobile / corporate)
- Full error output with `--verbose` flag
- Server logs if relevant

---

*Punch is zero-profit. Contributors keep the copyright in their contributions and license them under AGPL-3.0-only.*
