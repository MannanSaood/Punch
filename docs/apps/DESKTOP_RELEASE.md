# Releasing the desktop app

What is there, and what only the owner can provide. Nothing in this file has been done yet.

## What there is now

The job `Unsigned installer` in `apps.yml` builds these for every pull request and every change on `main`, installs each one, checks that the app keeps running, and removes it again. They are at the end of the page of a run, under "Artifacts", for 30 days. They are not a release.

| System | File | What a person sees, because it is not signed |
|---|---|---|
| Windows 10 and 11, 64 bit | `Punch_..._x64-setup.exe`. For one account, without administrator rights. Adds "Send with Punch" to the menu of files and folders | "Windows protected your PC". It only continues after "More info", "Run anyway" |
| macOS, Apple silicon | `Punch_..._aarch64.dmg`. "Send with Punch" is a service in the menu of the Finder | It cannot be opened at first. Someone has to allow it in System Settings, Privacy & Security |
| Linux, 64 bit | `.deb` for Debian and Ubuntu, `.AppImage` for others. Built on Ubuntu 22.04, so older systems do not work. Only the `.deb` adds "Send with Punch" to file managers | Nothing |

Each artifact has a file `SHA256SUMS`.

There is no installer for Intel Macs, for Windows on ARM and for Linux on ARM.

## What the owner has to provide

Do not send any of this in a chat, and do not commit it. It goes into the secrets of the repository on GitHub, in an environment that asks for approval.

### 1. Windows: a code signing certificate

Without it, the warning above appears. One of these:

- **Azure Artifact Signing** (it was called Trusted Signing). A monthly fee. Microsoft checks who you are, and it is only offered in some countries. The key stays with Microsoft. Needed: an Azure account, a verified identity, a certificate profile, and an app registration that GitHub may use without a password.
- **A certificate from another company** (OV or EV). A yearly fee. The key has to be in a hardware token or in their cloud, so ask how GitHub Actions can use it before buying.

A signature alone does not remove the warning at once. Windows also wants to have seen the program often enough.

### 2. macOS: the Apple Developer Program

A yearly fee. Needed:

- a "Developer ID Application" certificate, exported with a password
- an App Store Connect API key for notarization: the key file, its ID and the issuer ID

`signingIdentity` in `tauri.conf.json` is `-` until then. That is a signature without a name: enough to start on Apple silicon, not enough for Apple to trust it.

### 3. Updates: a key and an address

The app has no updater. Left out on purpose, because whoever has this key can run programs on every computer with Punch.

- **A key pair** made with `npx tauri signer generate`, on a computer that the owner trusts. The public key goes into `tauri.conf.json`. The private key and its password become two secrets. Keep a copy offline: if it is lost, no installed app can be updated any more. If it is stolen, installed apps cannot be told to stop trusting it.
- **An address** for the update file. Releases on GitHub are enough.
- **A decision:** whether Punch looks for updates by itself. That tells GitHub the address of the computer, so it should be asked first, or be off at the start.

### 4. A decision to release

Version, notes, a tag, and the text of the download page. `release.yml` builds only the command line now.

## What remains to be built after that

1. Signing in a job that runs only for tags and waits for approval.
2. The updater plugin, with a question before it installs anything.
3. Installers for Intel Macs, and for ARM if somebody asks for them.
4. The app in the release, next to the command line.

Prices and rules above change. Check them before paying.
