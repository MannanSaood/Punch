# Test report: app to app

**Status, 30 December 2026: not finished.** The desktop app and the `punch` command passed everything that one Windows computer can show, and the Android app passed its test in an emulator. **A real phone, the phone with the desktop app, real Macs and Linux desktops, and two real networks** are still open. Nothing is released before every case below has passed, or the owner accepts the gap.

- **Passed** means that it ran and did what it should. Who ran it, and where, is in the last column.
- **Not tested** means just that. It never means "probably works".
- The cases come from the brief for the apps, section 8.

## How it was tested

| Name | What it is | Where |
|---|---|---|
| **both** | `apps/punch-app/test/with-command.ts`: the real desktop app and the `punch` command as two devices. No relay is allowed, so everything has to be direct. Files are compared by their SHA-256 | Windows 11, and CI on Windows |
| **pair** | `apps/punch-app/test/pair.ts`: two real desktop apps, used through their pages | Windows 11, and CI on Windows |
| **phone** | `apps/punch-app/test/drive.ts` and `phone.ts`: the real Android app in an emulator (Android 15), and the `punch` command as the other device | CI on Linux |
| **core** | Tests of `core/`, between two "devices" in one program, partly with the real server | CI on Windows, macOS and Linux |
| **lab** | `core/punch-core/tests/nat_lab.rs`: simulated routers between two devices | CI on Linux |

**What these do not show.** Both devices were on one computer, or behind simulated routers. That proves that the parts work together. It proves nothing about hole punching between real networks.

## Pairs

| From and to | Files, chat, ports | Pairing, permissions, removing | Terminal | How |
|---|---|---|---|---|
| Windows app and Windows app | Passed | Passed | Passed | pair |
| Windows app and command on Windows, both directions | Passed | Passed | Passed | both |
| Command and command | Passed | Passed | Passed | core |
| Android app and command | Files and chat passed. Ports **not tested** | Pairing and giving a permission passed. Taking one away and removing **not tested** | Passed, from the phone to the computer | phone |
| Android app and Windows app | **Not tested** | **Not tested** | **Not tested** | |
| Android app and macOS or Linux app | **Not tested** | **Not tested** | **Not tested** | |
| Windows app and macOS or Linux app | **Not tested** | **Not tested** | **Not tested** | |
| macOS app and Linux app | **Not tested** | **Not tested** | **Not tested** | |
| Android app and Android app | **Not tested** | **Not tested** | | Needs two phones |

The apps for macOS and Linux are built, installed, started and removed in CI. Nobody has used one.

## Functions, desktop app and command

| Case | App to command | Command to app | How |
|---|---|---|---|
| Send a file with a code | Passed | Passed | both |
| Decline a file, and nothing arrives | Passed | Passed | both |
| Stop while it runs; an incomplete file never looks complete | Passed | Passed | both |
| Continue with the same code after an interruption | Passed | Passed | both |
| Large file, 400 MB | Passed | Passed | both |
| Larger than 4 GB | **Not tested** | **Not tested** | Too little space on the computer |
| Send to a paired device | Passed | Passed | both |
| Chat | Passed | Passed | both |
| Port, TCP and UDP, paired | Passed | Passed | both |
| Port, TCP and UDP, with a code | Passed | Passed | both |
| Pair, same words on both | Passed | Passed (between two apps) | both, pair |
| Pairing alone allows nothing | Passed | Passed | both, core |
| Terminal, after a person allows it | Passed | Passed | both |
| Taking a permission away ends a terminal | Passed | Passed (between two apps, after the terminal) | both, pair |
| Removing a device ends its terminal and port at once, and it can no longer ask | Passed | | both |
| Works after a new start, with the same key | | Passed | both |

## Functions, Android app in the emulator and command

| Case | Result |
|---|---|
| Receive with a code, over a direct connection | Passed |
| Decline, and nothing arrives | Passed |
| Send a file that another app shared | Passed |
| 200 MB while the app is in the background | Passed |
| Chat, also in the background | Passed |
| Stop what runs with the button of the notification | Passed |
| A question in the background is only a notification, and a tap opens it | Passed |
| Pair, and give a permission | Passed |
| Terminal on the computer, with the extra keys; four more right after a new start | Passed |
| Throwing the app away ends everything. "Back" does not | Passed |
| The same key after a new start | Passed |
| Continue with the same code after an interruption | **Not tested** |
| Ports, taking a permission away, removing a device | **Not tested** |
| A computer cannot open a terminal on the phone | Not tried from outside. The code that starts a terminal is left out of the build for phones, and pairing on a phone does not offer it |

With the desktop app, one more measurement: the app removed the command in under 0.1 seconds. With `punch devices deny`, a terminal ended about 1 second after the command was started.

## Conditions

| Condition | Result | How |
|---|---|---|
| Relays turned off | Passed, on one computer | both |
| Relay as the last resort | Passed between simulated routers, command only | lab |
| Direct only, refused if there is no direct way | Passed between simulated routers, command only | lab |
| Same Wi-Fi, two devices | **Not tested** | |
| Two different networks | **Not tested** | |
| Mobile data | **Not tested** | |
| Changing the network during a transfer | **Not tested** | |
| App in the background | Passed in the emulator, for minutes. Hours, and phones that end apps early: **not tested** | phone |
| Phone locked, phone restarted | **Not tested** | |
| An older version with a newer one | **Not tested**. The only published version, v0.9.2, cannot use the present server at all | |

## Found on the way

| Problem | State |
|---|---|
| If the server refused because of too many connections from one address, the app said "You are offline" | Fixed: it says to wait a minute |
| The server lets one address connect about 20 times a minute. Several devices in one home share an address, so a busy home could reach that | **Open.** The limit also slows down guessing of codes. A decision for the owner, together with real use |
| After the other side is cut off without a goodbye, the sender takes about 30 seconds to say "Connection lost" | Works as designed. The code stays valid meanwhile |
| Two tests that share a port twice with one code hung, once each, in CI. One sent a single UDP packet without repeating it, which may have been its reason. The other does not use UDP. Afterwards both passed 250 times each on Windows and Linux machines of GitHub | **Open, not explained.** A possible reason: the goodbye of one side got lost, and the other side then waits about 30 seconds and does not count that session. Both tests now say how far they came |
| In one run, the page of a terminal on the phone closed by itself a second after it had opened | **Open, not explained.** Not seen in the 11 terminals opened since. Every run now writes down what closes such a page |
| Guessing a port works by chance. It made 244 of 245 connections in the lab direct, half of them within 2.4 seconds, and the slowest took 5.4. The other one stayed on the relay | Expected. The lab now tries a second time, and says so |
| Debug builds send about 5 MB/s on one computer | Not a measurement of the product: builds for people are optimised. Measure it with the installers |

## What the owner has to test

This needs an Android phone and a second computer. **About an hour.** Write "yes", "no" or a remark behind each line.

**Get ready**

- Windows, macOS and Linux: open the newest green run of [Apps on `main`](https://github.com/MannanSaood/Punch/actions/workflows/apps.yml?query=branch%3Amain), and download the installer from "Artifacts" at the bottom. They are not signed, so Windows and macOS warn.
- Android: `android-debug-apk` from the same place. Unpack it, copy the `.apk` to the phone and open it. It is signed with a test key: remove it before you install a real release.
- All devices need apps from **the same run**.
- **Turn off Tailscale and every other VPN.**

**1. Two real networks. The most important test.** Put the second computer on the hotspot of the phone, and turn off Wi-Fi on the phone.

1. On both: Settings, Network check, "Copy result". Keep both.
2. Send a file of about 100 MB with a code, in each direction. Does it say **Direct**? How long until it does?
3. Do step 2 ten times in each direction. How many were direct?
4. Turn on "Direct only", and send once more.

**2. The phone**

1. Send a photo to the computer, and one back. Is it in Downloads/Punch, and does it open?
2. Pair the phone and the computer. Are the four words the same?
3. Start a large file, then lock the phone for two minutes. Does it finish?
4. Start a large file on Wi-Fi, then turn Wi-Fi off. What happens?
5. Open a terminal on the computer, five times, twice of them right after starting the app. Does one ever close by itself? Does the phone ask for your finger? Does the computer say that the phone was unlocked?
6. Stop the terminal with the sign on the computer. Does it end at once?
7. Remove the phone on the computer while a terminal is open. Does it end within a second?
8. Restart the phone. Is the computer still in the list, and reachable?

More steps for the phone, if you have the time, are in the [contract](APP_CONTRACT.md#test-on-a-real-phone).

**3. The desktop app**

1. Drop files onto the window. Right-click a file, "Send with Punch".
2. Let the other device open a terminal, and put another program in full screen. Is the sign still there? And on a second monitor?
3. Click every entry of the tray menu.
4. On a Mac and on Linux, if you have one: send a file, pair, and open a terminal.
