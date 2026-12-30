# Releasing the desktop app

What is there, and what only the owner can provide. The steps for a signed release are built, but have never run: they need the keys.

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

### 3. Updates: a key

The app can update itself, but it is switched off because there is no key. Settings says so. Whoever has this key can run programs on every computer with Punch.

1. On a computer that you trust, in `apps/punch-app`: `npx tauri signer generate -w <a file outside the repository>`. Choose a password.
2. Put the text of the `.pub` file into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`, through a pull request. It is not a secret.
3. The private key and its password become secrets, see below.
4. Keep a copy of both offline. If the key is lost, no installed app can be updated any more. If it is stolen, installed apps cannot be told to stop trusting it.

An app that was installed before the key was there cannot update itself. Its owner has to install the next one by hand.

The update file is `latest.json` in the latest release on GitHub. **Once there was a release with the app, every later one needs the app too.** If the newest one has only the command line, apps say that there is no update for them. Apps never see a release that is marked as a trial.

### 4. The environment on GitHub

In the settings of the repository, under "Environments":

1. Make one named `app-release`, with yourself as "Required reviewer", and only for tags that start with `v`. **Without the reviewer, everybody who can push a tag can sign.**
2. Before you approve, check that the commit of the tag is on `main` and is the one you want. A tag can bring its own, changed `release.yml`.
3. Put these secrets into it, not into the secrets of the whole repository:

| Secret | Needed | What |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | Always | The text of the private key for updates |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Always | Its password |
| `APPLE_CERTIFICATE` | For macOS without a warning | The exported certificate, as base64 in one line |
| `APPLE_CERTIFICATE_PASSWORD` | With it | The password of the export |
| `APPLE_SIGNING_IDENTITY` | With it | `Developer ID Application: <name> (<team>)` |
| `APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_CONTENT` | With it | Issuer ID, key ID, and the text of the `.p8` file |

4. Make a variable of the repository (not a secret) named `APP_RELEASE` with the value `true`. Without it, a release contains only the command line, as before.

GitHub asks you twice for each release: for the job that packs and signs for macOS, and for the job that signs the updates and alone has the key for them. Neither compiles anything, so no code of a dependency runs next to your secrets, except the tool of Tauri that packs and signs.

**The certificate for Windows is not connected yet.** How depends on which one you buy: Azure needs a login step and `signCommand` in the configuration, others need their own tool. Tell whoever continues this which one it is. Without it, the app still updates itself, and Windows shows its warning when somebody installs it.

### 5. A decision to release

The version in `package.json` and `tauri.conf.json`, notes, a tag, and the text of the download page. With the variable above, `release.yml` builds the app for a tag, signs it, checks every signature with the key in the app and for this version, writes `latest.json`, and publishes everything together. If one part fails, nothing is published.

**`release.yml` does not install and start the app.** The checks in `apps.yml` do that, for the change on `main`. Tag only a change whose checks have passed, and install each file by hand once before you tell people about it.

## What remains to be built after that

1. The signature for Windows, once there is a certificate.
2. Installers for Intel Macs, and for ARM if somebody asks for them.
3. The first real run. Start with a trial such as `v0.11.0-rc.1`, which shows whether building and signing work. Updating an installed app can only be tried with two normal releases.

Prices and rules above change. Check them before paying.
