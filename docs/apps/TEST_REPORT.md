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
| Android app and command | Files, folders and chat passed. A port of the computer passed; sharing one of the phone is **not tested** | Passed | Passed, from the phone to the computer | phone |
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

## Functions, two desktop apps

Both on one computer with Windows. The person's part, such as every click on a question, is done by the test.

| Case | Result |
|---|---|
| Send two files and a whole folder to a paired device | Passed. The folder was a small one |
| The same files for two paired devices at once: one says no, and the other one gets them | Passed on Windows, without windows |
| One code for three people who send files: two with the same name get a folder each, one is refused, and the code ends. And one code for two people who get files: nothing is said about the files before a yes | Passed on Windows, without windows, with all of them on one computer. The screens in a browser |
| Six people enter the same code at the same moment | Passed, also with the real server. The server lets 16 wait for their turn |
| Two real apps on one Windows computer: one collects a file and hands one out, with the questions on both sides | Passed. It found that starting such a code ended the app, which is fixed |
| The same with several real people, computers and phones, or a large group in one Wi-Fi | **Not tested** |
| Text for the clipboard of the other device: only after a yes, by button and by shortcut | Passed in CI only. On a computer that somebody uses, the test skips it, so that it does not replace what is on the clipboard |
| Renaming a paired device: names stay unique, permissions stay, and the name also changes in open sessions | Passed on Windows, and its screens in a browser |
| Two programs want the shortcut for the clipboard, and the second one says so | Passed in CI only |
| A shared clipboard between two apps on one computer: only if both sides turned it on, the latest text arrives, and nothing after it is turned off on either side | Passed on Windows, with a file in place of the clipboard |
| Noticing what somebody copies, and leaving out what is marked as secret | **Not tested with a real password manager.** A test in CI only checks the mark that Punch itself sets, on Windows and macOS |
| A link between two apps on one computer: the question shows it, and it opens only with the tick | Passed on Windows, with a file in place of the browser |
| Ringing and the battery: refused without the permission, three times a minute with it | Passed on Windows, with a file in place of the sound |
| A phone that really rings, also when silent, and the battery that it tells | **Not tested** |
| Notifications of a phone: nothing without a yes on both sides, several become one call, and they stop when one side turns it off | Passed on Windows, with a list in place of the screen |
| Notifications that Windows, macOS or Linux really shows, and those of a real phone | **Not tested** |
| The screen on a TV: starting, pictures and sound, 8 % of all packets lost, ending it on either side | Passed on Windows with a pretended TV on the same computer, and a drawn picture. 352 pictures in 12 seconds arrived and could be decoded in order |
| The same with the receiver that Google publishes itself (Open Screen), built on a computer of GitHub | Passed. It proved who it is, took H.264 at 1920 × 1080 with sound, and never asked for a whole picture again in 12 seconds. It threw away the first packets, because Punch told it the time too late. That is changed |
| The screen on a TV in another network, in simulated networks: three minutes on each of six lines, three times | Passed on five of them, with at most 0.2 seconds with the same picture. With 3 Mbit/s of upload, one stop of 0.7 seconds. See [the numbers](CONNECTIVITY.md) |
| Punch on a TV: the page with a remote control, pairing, being found by a far computer, also after a restart of the TV, and not any more without the permission | Passed in an emulator of a TV (Android 16), in CI. One press of the remote control was often lost in the first two seconds after Punch had opened. Real TVs: **not tested** |
| The screen of a phone on a TV, in `core`: the questions, a no to that of Android, pictures and sound, the size that the TV wants, ending it on the phone and at the TV | Passed on Windows, with a pretended TV and a list in place of the screen |
| The same with the app: both questions, a warning that the TV cannot prove that it is one, going on while another app is in front, the notification, "Stop" | In CI, in an emulator (Android 15) with a pretended TV on the computer. Only the pictures: no app plays sound there. **Not tested:** turning the phone, a real phone, a real TV, and whether real TVs take pieces of sound that are 20 ms long. Chrome sends 10 ms |
| The screen of a phone on a computer: the question of Punch and those of Android, a no to those of Android, seeing, hearing a tone, touching, typing, turning the phone, a question that comes meanwhile, ending it on the phone, locking the phone | Passed in an emulator (Android 15), in CI, with a program in place of the computer's window. A no to the question of Punch: **not tested** there |
| The screen of a real phone on a computer: OnePlus with OxygenOS 16, an earlier basic version, and Windows | **The owner saw the picture**, sharp and with the right shape, on 2 January 2027. Nothing else of it was tried there: not the sound, the delay, turning the phone or longer use |
| The full version on a phone in a country where Play Protect blocks it | **It was blocked.** That is why there is a [basic version](APP_CONTRACT.md#two-versions-for-phones), which went in |
| Using a real phone from a computer, a shared clipboard with it, and sharing links | The owner says that they did all of it on 2 January 2027, and named no problem. No details are known |
| The window for it on Windows: pictures, mouse, keyboard, closing it | Passed with the real app and a program in place of the phone, which shows a drawn picture |
| The same with a real phone: using it with mouse and keyboard, for longer, its delay, on a Mac and on Linux, and Android 11 to 14 | **Not tested** |
| The screen on a real TV, also one in another network, a real screen for longer than some seconds, and the sound of the computer | **Not tested** |
| Vibration: which touch asks for which one, and each part can be turned off | Passed in a browser, with a list in place of the phone |
| How that feels on a real phone | **Not tested** |
| Media keys between two apps on one computer: refused without the permission, no question with it, nothing else possible, and over when it is taken away | Passed on Windows, with a list in place of the real keys |
| The pointer between two apps on one computer: asked each time, nothing is done while Punch asks something, and the shortcut's command ends it and lets go of the button | Passed on Windows, with a list in place of the real pointer. Skipped in CI on Windows, where tests run as Administrator |
| The real pointer moves | Only in CI, on Windows and Linux with X11, by a test that moves it itself. **Not tested** on a Mac, and never from a phone |
| "Share" in another Android app, with text or a link | Only what the owner did, see above |
| A shared clipboard with a phone | Only what the owner did, see above. Neither the two minutes nor the mark of Android |
| Save a port with a name, and open it again with one click | Passed. The other device was asked nothing new, because it allowed ports |
| A picture of a chosen device comes without a question, after a yes to that | Passed. Files that still need a question, the limits for a day, and files after a refusal: in `core` only |
| Use the relay once, for a file and for a terminal | Tested in a browser with a pretended Rust, and in `core`. With two real devices and a relay: **not tested** |
| The amount of data that went through a port | Counted in `core`, shown in the browser test. **Not compared** with another program |
| Look for an update, say no, a wrong signature, a wrong version, a page that asks again and again | Passed, with a pretended GitHub (`drive.ts`) |
| Install a real update, and start again as the new version | **Not tested** on any system. It needs a key and two releases |
| Build, sign and publish the app with `release.yml` | **Not tested.** It needs the keys of the owner |
| A QR code beside each code | Read back by another library in a unit test. With a real camera: **not tested** |

**"Send with Punch" in the menu of the file manager**

| System | What was tested in CI | Not tested |
|---|---|---|
| Windows | The entries for files and folders are there after installing and gone after removing | A click in the Explorer |
| macOS | The system finds the service, and it hands a file to Punch. Text that is no file is ignored | A click in the Finder |
| Linux | The files for GNOME, KDE, Cinnamon and Xfce are in the package | Any click, in any file manager. The AppImage has no such menu |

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
| Continue with the same code after Android ended the app | Passed |
| Receive a whole folder, beside one of the same name | Passed |
| Choose a whole folder in the dialog of the system, and send it | Passed, with a folder on the phone. Folders of other storage apps: **not tested** |
| Use a port of the computer, until the computer takes the permission away | Passed |
| Give that port a name, and open it again under the name, at the same local address | Passed |
| The phone takes a permission away, and nothing is asked any more | Passed |
| Remove a device, and it cannot come back | Passed |
| Scan a QR code | Passed with a picture in place of the camera. Another QR code is refused and not opened. A real camera: **not tested** |
| Stay reachable: off at first, asks, a file comes without a window, the notification turns it off, after a restart of the phone | Passed. Battery, and a phone that lies still for hours: **not tested** |
| The tile switches it on and off, and asks before the first time | Passed |
| Text for the clipboard, both ways: refused without the permission, asks with it, also 512 KB, and nothing of it in the log or the history | Passed. The other side was a small program with the same core, not the desktop app |
| Pictures without a question: off at first, asks, two arrive while the app is closed, one notification for both that a tap removes, a PDF still asks, and off again | Passed. On mobile data, or when the phone leaves the Wi-Fi meanwhile: **not tested** on a phone, only the shared part |
| Use a relay for one session | Passed in the emulator, through one of the public relays, while the computer let no UDP in: a port, a file with a code, and a terminal. "Direct only" refused each of them first. For the port, a no changed nothing, and the yes counted only once. Between two real networks: **not tested** |
| Android replaces the window because its colours change | Passed |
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
| Phone restarted | Passed in the emulator | phone |
| Phone locked | **Not tested** | |
| An older version with a newer one | **Not tested**. The only published version, v0.9.2, cannot use the present server at all | |

## Found on the way

| Problem | State |
|---|---|
| If the server refused because of too many connections from one address, the app said "You are offline" | Fixed: it says to wait a minute |
| The server lets one address connect about 20 times a minute. Several devices in one home share an address, so a busy home could reach that | **Open.** The limit also slows down guessing of codes. A decision for the owner, together with real use |
| After the other side is cut off without a goodbye, the sender takes about 30 seconds to say "Connection lost" | Works as designed. The code stays valid meanwhile |
| Two tests that share a port twice with one code hung, once each, in CI. One sent a single UDP packet without repeating it, which may have been its reason. The other does not use UDP. Afterwards both passed 250 times each on Windows and Linux machines of GitHub | **Open, not explained.** A possible reason: the goodbye of one side got lost, and the other side then waits about 30 seconds and does not count that session. Both tests now say how far they came |
| In two runs, the page of a terminal on the phone closed by itself a second or two after it had opened | Fixed. A third run wrote down what happens: with the first key of a keyboard, Android gave the focus to the page and moved it to the first button, and the next key pressed "Stop". Now the page has the focus from the start, the terminal takes it back, and a key that is typed never presses that button |
| Letters that were typed fast into a terminal could change places | Fixed: each key waits until Rust has the one before |
| The notification about pictures that came without a question stayed after a tap, if Android had put it together with "Punch stays reachable" | Fixed: it is on its own |
| When Android replaced the window of the app, the page in the old one went on unseen | Fixed: it ends with its window |
| Guessing a port works by chance. It made 244 of 245 connections in the lab direct, half of them within 2.4 seconds, and the slowest took 5.4. The other one stayed on the relay | Expected. The lab now tries a second time, and says so |
| Debug builds send about 5 MB/s on one computer | Not a measurement of the product: builds for people are optimised, and the Android app for testers is now as well. Measure it with the installers |
| Transfers over Wi-Fi and mobile data were slow | Changed. Between simulated networks they are [several times as fast](CONNECTIVITY.md). **Not measured on real Wi-Fi, 4G or 5G**, and not how much battery it takes |
| Films through a forwarded port got stuck on lines that were fast enough | Changed. In the lab, 4K goes on without a pause over [every line that was tried](CONNECTIVITY.md). **Not tested with a real Jellyfin server** |

## What the owner has to test

This needs an Android phone and a second computer. **About an hour.** Write "yes", "no" or a remark behind each line.

**Get ready**

- Windows, macOS and Linux: open the newest green run of [Apps on `main`](https://github.com/MannanSaood/Punch/actions/workflows/apps.yml?query=branch%3Amain), and download the installer from "Artifacts" at the bottom. They are not signed, so Windows and macOS warn.
- Android: `android-debug-apk` from the same place. This is the [basic version](APP_CONTRACT.md#two-versions-for-phones). Unpack it, copy the `.apk` to the phone and open it. It is signed with a test key: remove it before you install a real release.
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
9. In the dark and in daylight, scan the code on the screen of the computer. Is it read within a second or two?
10. Turn on "Stay reachable", close the app, and leave the phone alone for a night. Can the computer still send it a file in the morning? How much battery did Punch use?
11. Send a folder from a cloud storage app, if you have one.
12. On the computer, allow the phone to use "Play, pause and change the volume" and "the pointer and the keyboard". On the phone, open the computer and then "Remote". Play some music, press the keys and turn the ring of dots. Is the volume easy to set? Then open the touchpad: move, click, scroll with two fingers, drag a window, type a few words. Is it quick enough? Press Ctrl+Alt+K on the computer. Does it end at once?
13. Devices, "Show on a TV", with a TV that has Google Cast. Is the TV in the list? Does Punch say that it could not prove to be one? Then leave Punch, play a video with sound, and turn the phone. Are picture and sound there, together, and how late? Stop it from the notification.

More steps for the phone, if you have the time, are in the [contract](APP_CONTRACT.md#test-on-a-real-phone).

**3. The desktop app**

1. Drop files onto the window. Right-click a file and a folder, "Send with Punch". On a Mac it is under "Services" or "Quick Actions".
2. Let the other device open a terminal, and put another program in full screen. Is the sign still there? And on a second monitor?
3. Click every entry of the tray menu.
4. Scan the code of the computer with the phone.
5. Copy some text, open the page of the other device, and send the clipboard. Does the other device ask first? Then turn on the shortcut for it.
6. Open a port of the other device, give it a name under "Ports", and open it from there the next day.
7. On the page of a device, let its pictures come without asking. Send a picture, then a folder with a `.exe` in it. Does Punch ask about the folder?
8. On a Mac and on Linux, if you have one: send a file, pair, and open a terminal.
