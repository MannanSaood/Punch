# Research for the desktop and Android apps

Checked on 29 December 2026. This is a base for the mockups, not a limit. Each track adds its own research here.

How far to trust an entry:

- **Read**: the linked page or source code was read.
- **Summary**: only a search result about the linked page was seen. Check it before relying on it.
- **Not read**: the page refused access. Nothing here depends on it.

## What matters most

1. **Transfer alone will not set Punch apart.** DashBeam already offers Iroh transfers, paired devices, a tray and an Android app. Punch adds port forwarding, shell and a code short enough to say aloud.
2. **Being on a list must not mean being trusted.** LocalSend accepts files from favourites by default. Punch should keep every permission off until someone turns it on.
3. **Pairing is where people get tricked.** Linked-device scams work because the victim approves a request they did not start. Approval screens must say what the other side will be able to do.
4. **Direct connections are the reason to choose Punch**, and they are not proven yet. See [CONNECTIVITY.md](CONNECTIVITY.md).
5. **Iroh's public relays are for development and testing**, by Iroh's own description. A public app needs a relay plan.
6. **The current dashboard style is too faint and too small to copy as it is.** See [DESIGN.md](DESIGN.md).

## File transfer

### LocalSend (read)

[Repository](https://github.com/localsend/localsend) · [Protocol](https://github.com/localsend/protocol) · [Releases](https://github.com/localsend/localsend/releases) · [Changelog](https://github.com/localsend/localsend/blob/main/app/assets/CHANGELOG.md)

- The receiver sees the sender's name and device type, plus the name, size and type of every file. They can accept some files and refuse others.
- Recent versions added keyboard shortcuts for accept and decline, a badge on encrypted devices, a Windows share target and an Android Quick Settings tile.
- Since 1.18.0, files from favourite devices are accepted automatically by default.
- It finds devices on the local network. Its protocol description has no verification code for people to compare.

**Borrow:** file details before accepting, shortcuts on the accept dialog, accepting part of a group.
**Avoid:** automatic acceptance by default, and a device list that does not show whether the device was verified.

### DashBeam, formerly AltSendme (read)

[Repository](https://github.com/tonyantony300/dashbeam) · [Releases](https://github.com/tonyantony300/dashbeam/releases)

- The closest app to this plan: built on Iroh, for desktop and Android, with a CLI and, since December 2026, iOS.
- It has paired devices, optional trusted devices whose files arrive without asking, a tray, start at login, and QR codes.
- It documents how to run your own relay and discovery servers.

**Borrow:** the Send button beside each paired device, a clear setting for your own relay.
**Avoid:** long codes as the main path.

### Blip (home page read; FAQ and security pages not read)

[Home page](https://blip.net/) · [Review](https://www.cultofmac.com/reviews/blip-file-transfer) (summary)

- Sends from the right-click menu or the phone's share menu, and resumes after an interruption.
- Reviews say files to your own devices arrive without a prompt, while other people have to accept. They also describe signing up with an email address.

**Borrow:** starting from the file rather than from the app; resuming without being asked.
**Avoid:** accounts.

### PairDrop (read)

[Repository](https://github.com/schlagmichdoch/PairDrop) · [FAQ](https://github.com/schlagmichdoch/PairDrop/blob/master/docs/faq.md)

- Pairs with a six-digit or QR code, and pairing lasts. Enter accepts and Esc declines.
- Its FAQ says that you still have to trust its server, and that a way to verify devices is planned.
- It warns before you close the page during a transfer.

**Borrow:** very few steps, and the warning before closing.
**Avoid:** permanent pairing without verification.

### KDE Connect (read)

[User guide](https://userbase.kde.org/KDEConnect) · [Device source code](https://github.com/KDE/kdeconnect-kde/blob/master/core/device.cpp)

- One device asks to pair and the other is prompted to accept. The source code also has a verification key for pairing.
- Each paired phone gets its own page of features. Files are sent from the file manager's right-click menu.
- The guide does not describe a question before a file is received.

**Borrow:** one page per device, with a switch for each capability.
**Avoid:** receiving files without asking.

## Devices and trust

### Signal safety numbers (support article not read)

[Signal's blog post](https://signal.org/blog/safety-number-updates/) (summary)

- Two people compare a number or scan one QR code, and can mark the contact as verified.
- A warning about a changed number only helps if there was an earlier number to compare with.

**Borrow:** one shared value that both people see, and a visible verified state.
**Avoid:** making the check optional. Few people will look for it later.

### Apple Contact Key Verification (read)

[Support article](https://support.apple.com/en-us/118246)

- Both people open the screen at the same time, compare a code in person or on a call, then tap "Mark as Verified".
- Apple shows an alert next to the contact's name when validation fails.

**Borrow:** both sides at the same time, and plain advice on how to compare.

### Matrix emoji verification (read)

[Specification source](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/modules/end_to_end_encryption.md)

- Shows seven symbols of six bits each, 42 bits together. One side commits to its key first, which is why such a short value is enough.

**Borrow:** the commitment, if Track A's design compares a short value. Words suit Punch better than emoji: they can be read aloud and fit the style.

### Tailscale (read)

[Device approval](https://tailscale.com/docs/features/access-control/device-management/device-approval) · [Tailscale SSH](https://tailscale.com/kb/1193/tailscale-ssh)

- A new device is shown as "Needs approval" and can send nothing until it is approved.
- Its SSH can ask the user to sign in again, for every connection or once per period (12 hours by default).
- A policy change also stops SSH connections that are already open.

**Borrow:** the pending state in the device list, a fresh check before shell, and revoking that ends live sessions.
**Avoid:** a 12-hour period as the default. Asking every time is safer for shell.

### Syncthing (read)

[Getting started](https://docs.syncthing.net/intro/getting-started.html) · [FAQ](https://docs.syncthing.net/users/faq.html)

- Two devices connect only when each has been set up to know the other. Device IDs are not secret.

**Borrow:** both sides approve.
**Avoid:** long IDs that people have to copy.

### Scams that use pairing and remote access

[Linked-device attacks](https://blog.gridinsoft.com/signal-linked-devices-hack/) (summary) · [Quick Assist](https://learn.microsoft.com/en-us/windows/client-management/client-tools/quick-assist) (read) · [AnyDesk permission profiles](https://support.anydesk.com/docs/setting-up-permission-profiles) (read)

- Attackers send QR codes that link the victim's account to the attacker's device.
- Quick Assist separates seeing the screen from controlling it, asks for each, and warns to allow a helper only if you started the contact yourself.
- AnyDesk uses named permission profiles and warns about the one that gives full access.

**Borrow:** separate steps for more dangerous access, and a warning at the moment of approval.

## Mobile terminal

[Termius](https://termius.com/) (home page read, support pages not read) · [Termius on Google Play](https://play.google.com/store/apps/details?id=com.server.auditor.ssh.client) (summary) · [Termux defaults](https://github.com/termux/termux-app/blob/master/termux-shared/src/main/java/com/termux/shared/termux/settings/properties/TermuxPropertyConstants.java) (read) · [Blink](https://docs.blink.sh/) (read)

- Termux shows two rows by default: Esc, `/`, `-` (with `|` on swipe), Home, Up, End, PgUp, then Tab, Ctrl, Alt, Left, Down, Right, PgDn.
- Blink hides its key row when a hardware keyboard is connected. Holding a modifier allows several combinations in a row.
- Termius protects device-bound keys with biometrics and lets people rearrange its key row. One Play review complains that an update replaced the arrow keys with upgrade buttons.

**Borrow:** Termux's arrow layout, sticky Ctrl and Alt, hiding the row for hardware keyboards.
**Avoid:** anything but keys in the key row.

## Desktop polish

### Linear (read)

[2024 redesign](https://linear.app/now/how-we-redesigned-the-linear-ui) · [2026 refresh](https://linear.app/now/behind-the-latest-design-refresh)

- The sidebar is a little dimmer than the content. There are fewer icons and separators, and neutral text has more contrast.

**Borrow:** quiet navigation, strong content, lines only where they separate something.

### Raycast (summary)

[Action panel](https://manual.raycast.com/action-panel) · [Keyboard shortcuts](https://manual.raycast.com/keyboard-shortcuts)

- Enter runs the main action. ⌘K or Ctrl K lists all others, each with its shortcut beside it.

**Borrow:** one main action per screen, and shortcuts shown where they apply.
**Avoid:** a command palette as the only way to find something.

## Platform facts that limit the design

### Android (read)

| Fact | Effect on the app |
|---|---|
| [User-initiated transfer jobs](https://developer.android.com/develop/background-work/background-tasks/uidt) are meant for long transfers from Android 14 on | First choice for transfers; older versions need a foreground service |
| The documentation does not say whether such a job may wait for the other person | Test on a phone before the design depends on it |
| A [`dataSync` service](https://developer.android.com/develop/background-work/services/fgs/timeout) may run for 6 hours in 24 | A phone cannot stay reachable all day this way |
| [Local network access](https://developer.android.com/privacy-and-security/local-network-permission) needs a permission when targeting Android 17 or later | Explain it before asking; test a refusal |
| [Live Updates](https://developer.android.com/develop/ui/views/notifications/live-update) do not list file transfer as a use | Use a normal progress notification |
| [Quick Settings tiles](https://developer.android.com/develop/ui/views/quicksettings-tiles) should not just open the app | The tile needs a real switch, such as "reachable" |
| Keystore and biometric pages name [EC keys](https://developer.android.com/privacy-and-security/keystore), with P-256 for StrongBox, and do not mention Ed25519 | Iroh's Ed25519 key has to be wrapped; the user-presence key should be a separate P-256 key |
| Touch targets should be [at least 48 dp](https://developer.android.com/guide/topics/ui/accessibility/apps) | Applies to every control |
| [Developer verification](https://developer.android.com/developer-verification) started in four countries in September 2026 and expands from 2027 | Decide how the Android app is distributed before Track B builds it |

### Tauri 2 (read)

| Fact | Effect on the app |
|---|---|
| Current version is [2.13.1](https://v2.tauri.app/release/); several plugins need Rust 1.94 | The app needs a higher minimum Rust version than `punch-core` (1.91). The pinned toolchain, 1.98, is enough |
| Linux [tray icons](https://v2.tauri.app/learn/system-tray/) report no clicks and have no tooltip by default | The `linux-ksni` feature may help. Nothing may exist only in the tray |
| [Update signatures](https://v2.tauri.app/plugin/updater/) cannot be turned off, and a lost key ends updates | Decide where the key is kept and backed up before the first release |
| The updater, start at login and global shortcuts are desktop plugins | Android updates come from its store or a new download |
| The pages read do not cover Android share targets or foreground services | Needs a small Kotlin plugin of our own |
| [Every window can call every command](https://v2.tauri.app/security/capabilities/) unless limited | List allowed commands per window, and check permissions in Rust as well |
| [Windows signing](https://v2.tauri.app/distribute/sign/windows/) and [Apple notarization](https://v2.tauri.app/distribute/sign/macos/) need a certificate or paid account | Your decision before a public release |

GNOME users may need [an extension](https://extensions.gnome.org/extension/615/appindicator-support/) to see tray icons.

### Iroh (read)

- [Relays](https://docs.iroh.computer/concepts/relays): the public ones limit traffic, promise no uptime, and are "suitable for development and testing".
- [Address lookup](https://docs.iroh.computer/concepts/address-lookup): records are signed, but the page does not say that they are encrypted. By default they go to a server run by Iroh's makers.
- [NAT traversal](https://docs.iroh.computer/concepts/nat-traversal): about 9 in 10 networks allow a direct connection, with no method given. Its test code leaves out a normal router against a hard NAT.
- [Release policy](https://docs.iroh.computer/about/release-policy): only the newest minor version gets fixes, so the apps must be easy to update.
- [Compatibility](https://docs.iroh.computer/compatibility): Android is listed as supported. No minimum Android version is given.

## Still to check

- How Termius handles gestures, locking and host verification (support pages refused access).
- Apple's and GNOME's current guidance on menu bar and tray icons.
- Ed25519 in Android Keystore. Android's source code has it, but the version it starts from was not confirmed.
- Whether a transfer job can wait for a peer, and how phone makers' battery savers treat it.
