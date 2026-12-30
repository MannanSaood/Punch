<p align="center">
  <a href="../README.md"><img src="assets/punch-logo.svg" width="520" alt="Punch"></a>
</p>

# Dependencies and releases

## Versions

- `core/Cargo.lock` is the tested set of Rust packages. Always build with `--locked`, and do not update it as part of unrelated work.
- `core/rust-toolchain.toml` names the Rust version that development, CI and releases use. `rust-version` in `core/Cargo.toml` is the oldest one that Iroh accepts.
- **Iroh must stay on a version that its public relays still serve.** They dropped 0.9x on 30 September 2026, which would have left Punch without a fallback when no direct connection is possible. They promise to serve 1.0 until its end of life; check the [release policy](https://docs.iroh.computer/about/release-policy) before staying on an old major version.
- Punch uses Iroh's `unstable-net-report` feature to learn what kind of network it is on. It may change in any Iroh release, so read the changelog before updating Iroh. Only `doctor.rs`, `path.rs` and `peer.rs` depend on it.
- These parts rely on how Iroh 1.7 behaves inside, which it does not promise. Run the NAT lab after updating it: adding or removing any address makes Iroh try to punch again (`direct.rs`), it accepts a loopback address from the other device (the tunnel of a guessed port), and its own port mapping only tries UPnP, so Punch does that itself (`map_port` in `peer.rs`).
- `core/fuzz` is a crate of its own with its own lock file, so that releases contain nothing of it. Run it on Linux with `cargo fuzz run messages` or `cargo fuzz run screen` in `core`; CI does so for two minutes each.
- `apps/punch-app/src-tauri` is a crate of its own with its own lock file as well, because the libraries for windows are large. **When something changes in `core/Cargo.toml`, run `cargo check` there too.**
- On Android, do not call Iroh's `install_android_jni_context`. The window library already does the same, and a second time ends the app. Check this after updating Iroh or Tauri.
- The app uses the clipboard through `arboard` (MIT or Apache-2.0), without its support for pictures. On Linux with X11 or Wayland, copied text is gone when the app ends.
- The desktop app updates itself with `tauri-plugin-updater` (MIT or Apache-2.0), and only once there is a key. After updating it or the command line tool of Tauri, read their changes: `release.yml` relies on `tauri bundle` packing what `tauri build --no-bundle` built, and on `tauri signer` putting the version into the signature. See [DESKTOP_RELEASE.md](apps/DESKTOP_RELEASE.md).
- `patchbay` and Iroh's relay server are only for the NAT lab (`--features nat-lab`). No release contains them.

Dependabot proposes updates once a month. The *Known vulnerabilities* workflow checks every week. Advisories that do not affect Punch are listed with the reason in `core/.cargo/audit.toml`.

## Making a release

1. Set `version` in `core/Cargo.toml`, run `cargo check` in `core` to update the lock file, and merge that to `main`.
2. Push a matching tag, for example `git tag v0.10.0 && git push origin v0.10.0`.

The release workflow runs the full CI, builds every platform with the dashboard included, and publishes the files with `SHA256SUMS` and a record of where they were built. Nothing is published if any step fails.
