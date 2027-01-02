# Features

**Status: approved on 29 December 2026.** Later changes need the owner's approval too.

- **v1** has to work and be tested before the first release.
- **Later** is not built in v1, but the design should leave room for it.
- **Exists** means `punch-core` can do it today. **Partly** and **New** need work in the core.

`D1` to `D3` and `M1` to `M3` are the names of the mockups, so features use `DT` and `AN`.

Reasons and sources are in [RESEARCH.md](RESEARCH.md).

## Both apps

| ID | Feature | When | In the core |
|---|---|---|---|
| S0 | **Direct connection first**, with the relay only as a last resort | v1, before everything else | Built: it waits, keeps looking, guesses ports and explains. **Not measured between real networks yet.** See [CONNECTIVITY.md](CONNECTIVITY.md) |
| S1 | Send one file with a code | v1 | Exists |
| S2 | See name, size, risk and file fingerprint before accepting | v1 | Exists in the library; the sidecar asks before it knows them |
| S3 | Progress and cancel | v1 | Exists |
| S4 | Continue an interrupted transfer | v1 | Exists |
| S5 | Show whether the connection is direct or relayed, and when it changes | v1 | Exists |
| S6 | Chat | v1 | Partly: made for a terminal, one line at a time |
| S7 | Port forwarding, TCP and UDP | v1 | Exists |
| S8 | Pair two devices, compare words, approve on both | v1 | New (Track A) |
| S9 | Permissions for each device, all off at first | v1 | New (Track A) |
| S10 | Revoke a device, which ends its live sessions at once | v1 | New (Track A) |
| S11 | History of transfers, ports, chats and shell sessions, without contents | v1 | Partly: no shell log, and chats only if switched on |
| S12 | Settings: device name, download folder, own server, own relay, direct only, logs | v1 | Partly: the relay is set by an environment variable |
| S13 | QR code next to every code | v1 | Exists. It only saves typing |
| S14 | Several files at once | v1 | New (P1) |
| S15 | Whole folders | v1 | New |
| S16 | Share the clipboard | v1 | Text only, with a click or a shortcut. By itself only if both sides turned that on |
| S20 | Send a link | v1 | The other side sees all of it, and can open it with the same click. On Android also with "Share" in other apps |
| S21 | Find a phone | v1 | A paired device makes it ring and sees its battery. Needs a permission |
| S22 | Control music and video on a computer | v1 | From a phone. Needs a permission, and nobody is asked each time. Not on Wayland |
| S23 | Use the phone as touchpad and keyboard of a computer | v1 | The computer asks each time, and shows a sign while it lasts. Not on Wayland. There is no picture of the screen |
| S24 | Your own name for a paired device | v1 | Like "My phone". Only on the device where it was given. It stays when the device is paired again |
| S25 | See the notifications of a phone on a computer | v1 | Android only. Both sides turn it on, and Android has a switch of its own. Nothing is kept, and nobody can answer from there |
| S26 | Feel buttons, the touchpad, scrolling and the remote | v1 | Android only. Each can be turned off under Settings, Vibration. It follows the touch feedback setting of the phone |
| S27 | Show the screen of a computer live on a TV | v1 | Windows only, and TVs with Google Cast. With sound. The system asks what to show each time. No AirPlay and no Miracast |
| S28 | The same on a TV in another network | v1 | Through a paired device near that TV, which needs a permission and cannot see the pictures. Only over a direct connection |
| S29 | Punch on the TV itself | v1 | Android TV and Google TV from Android 11, with Google Cast. Then no other device is needed near that TV. It does nothing else there |
| S34 | Show an Android phone live on a TV | v1 | TVs with Google Cast, here or near a paired device. The whole screen, with the sound of media and games. In both versions of the app. Films of apps that forbid it stay black |
| S30 | See and use an Android phone from a computer | v1 | Both ask each time, Punch and Android. With the sound of media and games, if Android is allowed to record audio. Only with the full version of the app. Calls and apps that forbid it stay silent. To touch, Punch has to be turned on once under Accessibility. Typing needs Android 13. No iPhone |
| S31 | Send the same files to several paired devices | v1 | Each gets a copy of its own and is asked by itself. The speed of the connection is shared between them |
| S32 | Collect files from several people with one code | v1 | Nobody has to be paired. A question for each of them, and a folder for each. Only in the apps, not in the `punch` command |
| S33 | Give the same files to several people with one code | v1 | The same way round. Who was not let in does not learn what there is |
| S17 | Saved connections, such as "Jellyfin on the home server" | v1 | In the app. A name for a port of a paired device, which still decides each time |
| S18 | Accept low-risk files from chosen devices without asking | v1 | Only pictures, sound, video and plain text, up to 1 GB a day. Off at first. |

## Desktop only

| ID | Feature | When | Notes |
|---|---|---|---|
| DT1 | Sidebar, and dropping files anywhere in the window | v1 | A file button does the same without dragging |
| DT2 | "Active now" bar with a stop button for each session | v1 | Always visible while something runs |
| DT3 | Everything works from the keyboard | v1 | |
| DT4 | Tray icon | v1 | An extra, never the only way; some Linux desktops hide it |
| DT5 | Start at login | v1 | Off until switched on |
| DT6 | "Send with Punch" on right-click | v1 | Files and folders. On Linux with the `.deb`, not with an AppImage |
| DT7 | Pick a running local service to share | v1 | Shows program and port; nothing is shared by listing it |
| DT8 | Host a shell, with live monitor and kill shortcut | v1 | After Track A. Off by default |
| DT9 | Open a shell on another desktop | v1 | After Track A |
| DT10 | Signed updates | v1 | Built, and off until the owner has made a key and backed it up. Punch asks before it installs one, and never looks by itself unless that is switched on |
| DT11 | History shared with the CLI | v1 | Same files in `~/.punch/logs` |
| DT12 | Clipboard shortcut | v1 | Off at first, for one device |

## Android only

| ID | Feature | When | Notes |
|---|---|---|---|
| AN1 | Tabs: Home, Devices, History, Settings | v1 | The mockups may propose something else |
| AN2 | Large Send and Receive buttons | v1 | |
| AN3 | Full-screen code | v1 | Readable from across a table |
| AN4 | Accept sheet | v1 | |
| AN5 | "Share to Punch" from other apps | v1 | Accepts several files at once (P1) |
| AN6 | Transfer notification with cancel | v1 | Keeps the transfer running in the background |
| AN7 | Open a shell on a desktop, with a key row (Ctrl, Tab, Esc, arrows) | v1 | After Track A. A phone never hosts a shell |
| AN8 | Fingerprint lock before every shell | v1 | Checked by the desktop, not only by the phone |
| AN9 | Warning before using mobile data | v1 | Shows the size; can be switched off |
| AN10 | Scan a QR code | v1 | Same as S13 |
| AN11 | Quick Settings tile | v1 | Switches staying reachable on and off, and shows which it is |
| AN12 | Stay reachable for paired devices while the app is closed | v1 | Off until switched on. A permanent notification can turn it off |

## Approved changes to the brief

All of these apply to the lists above and to every track.

| ID | Change | Why |
|---|---|---|
| P1 | Move **several files at once** (S14) to v1. Folders stay later | Sharing five photos is a basic use of a phone, and Android's share menu sends several files at once. It changes the transfer protocol, which is cheaper now than after a release |
| P2 | Keep QR codes, camera scan and the clipboard shortcut in **Later** | The brief lists them both as later and as app features. A ten-character code is quick to type, and QR codes are a common way to trick people into linking a device |
| P3 | Right-click "Send with Punch" on **Windows in v1**, macOS and Linux later | Each system needs its own solution. Dropping files covers the others in v1 |
| P4 | In v1 a phone is reachable only while the app is open or a session runs. **Staying reachable and the tile come later** | Android limits background services, and a tile that only opens the app goes against its guidance |
| P5 | Say **file fingerprint** for a file, **verification words** for a device, and **unlock** for a finger or face | "Fingerprint" now means three things. The file one comes from the file's checksum. It identifies the file, not the person who sent it |
| P6 | Add a **warning before shell access** is allowed: "Did someone ask you to do this?" | Scams rely on people approving access they did not start |
| P7 | Extend the **risk list** and stop calling anything "generally safe" | `.py`, `.lnk`, `.hta`, `.html`, `.iso`, `.docm`, `.desktop`, `.appimage` and files without an extension count as low risk today. On Android an `.apk` should be high risk. This has to come before S18 |
| P8 | When a file with that name exists, offer **"Keep both"** | Today the transfer fails after the receiver has accepted |
| P9 | **Recognise sessions by device name** in history once devices are paired | History shows temporary keys now, which mean nothing to a person |
| P10 | English only in v1, with **all text kept in one place** | Translation can follow without touching the screens. The fonts of the apps cover Latin letters only |
| P11 | Support **Android 11 and later** | Older versions cannot combine strong biometrics with the screen lock in one prompt. Track A4 confirms this with a real build |
| P12 | Add **one warning colour** to the monochrome palette, for high-risk files, live shells and destructive actions | Someone controlling your computer must not look like any other label. See [DESIGN.md](DESIGN.md) |
| P13 | Do the **direct connection work as its own track, before Track A changes any code** | It is the main reason to use Punch, both apps depend on it, and it changes the same files as Track A. Track A's design and the mockups can run at the same time |

### Changed after that

**30 December 2026.** The owner asked for everything marked "Later" to be built now. This replaces P2, P3, P4 and the part about folders in P1. "Not planned" stays as it is.

## Not planned

- Accounts, advertising, usage tracking or a central history.
- Hosting a shell on a phone.
- Hosting a shell as root or Administrator.
- Permanent codes, or the old four-digit codes and tokens.
