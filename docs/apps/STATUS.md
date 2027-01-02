# Status

Shared memory for all tracks. **Read the version on the latest `origin/main` before starting any phase.** Your own copy may be old.

Last updated: 1 January 2027

## Gates

On 29 December 2026 the owner chose **"No stops"**: the recommended security design is used without their review, everything is built and merged when all checks pass, and they test it all at the end. Gates that went ahead this way say so. This does not cover releases, tags, paid certificates, secrets or publishing to a store: ask for those.

| Gate | Status | Date |
|---|---|---|
| Phase 0: features and design rules | **Approved** | 29 December 2026 |
| N: direct connections, tested on real networks | Code merged. **Not tested on real networks yet** | |
| A1: security design | **Went ahead without the owner's review** ("No stops") | 30 December 2026 |
| A4: reimplementation, core and frame for the apps | **Went ahead without the owner's review** ("No stops") | 30 December 2026 |
| B1: Android mockup | **Approved**: M1 | 29 December 2026 |
| B2: Android app | **Went ahead without the owner's review** ("No stops") | 30 December 2026 |
| C1: desktop mockup | **Approved**: D1, sidebar | 29 December 2026 |
| C2: desktop app | **Went ahead without the owner's review** ("No stops") | 30 December 2026 |
| New look of both apps | Built from the owner's feedback on pictures, see [DESIGN.md](DESIGN.md). It replaces the look of M1 and D1. **The owner has not used the built apps yet** | 30 December 2026 |
| Final test run | **Not finished**: passed on one computer and in an emulator. Real devices and networks are open, see the [report](TEST_REPORT.md) | |

- Forking may start once this file is on `main`.
- **A2** needs A1, and the code of track N merged (P13).
- **B2** needs A4 and B1. **C2** needs A4 and C1.

## Tracks

| Track | Branch | Owns | Now |
|---|---|---|---|
| N: direct connections | `feat/direct-first` | `core/`, `server/` until it is merged, `CONNECTIVITY.md` | Merged on 29 December 2026 ([pull request](https://github.com/MannanSaood/Punch/pull/13)). The real network tests (N4) are open |
| A: shell and paired devices | `feat/paired-shell` | `core/` and `server/` after track N, `apps/punch-app` until A4 is approved, `SECURITY_DESIGN.md`, `APP_CONTRACT.md` | Done: A1 to A3 ([pull request](https://github.com/MannanSaood/Punch/pull/14)), A4 ([pull request](https://github.com/MannanSaood/Punch/pull/15)) |
| B: Android | `feat/android` | `docs/apps/mockups/mobile/`, then `apps/punch-app/src/mobile` and Android files | B1 approved (M1). B2 is built ([shared parts](https://github.com/MannanSaood/Punch/pull/29), [app](https://github.com/MannanSaood/Punch/pull/30)). A real phone is not tested yet |
| C: desktop | `feat/desktop` | `docs/apps/mockups/desktop/`, then `apps/punch-app/src/desktop` and desktop files | C1 approved (D1). C2 is built ([shared parts](https://github.com/MannanSaood/Punch/pull/32), [app](https://github.com/MannanSaood/Punch/pull/33)). Everything that was marked "Later" for computers is built too. Signing and updates wait for the owner: [DESKTOP_RELEASE.md](DESKTOP_RELEASE.md) |

After A4, `apps/punch-app/src/shared` and `core/` change only through small separate pull requests.

## After the first testers

The owner gave the test builds to people. On 1 January 2027 they chose this order, and to go on without them. Releases, tags, certificates, secrets and stores still wait for them.

| What | Why | Now |
|---|---|---|
| Speed | Slow over Wi-Fi to mobile data and 5G, and does not fill a fast line | Built, and [measured](CONNECTIVITY.md) on one computer and in simulated networks. **Not measured between two real ones** |
| Entering a code under Ports and Chat too | People did not look for it under "Receive" | Built. Any code works in each field |
| Offering "Stay reachable" after pairing | People expect the phone to be there like an iPhone for a Mac | Built. It stays off until somebody turns it on |
| Shared clipboard | "Ctrl+C and Ctrl+V" across devices | Built. Off until both sides turn it on. **The owner has not looked at its [design](SECURITY_DESIGN.md#a-shared-clipboard)** |
| Links, battery, ringing | What else Apple devices do with each other | Built, **not tried on a real phone** |
| A phone as remote, touchpad and keyboard of a computer | The same | Built, **not tried with a real phone, a Mac or Linux**. The pointer is as powerful as a terminal, and **the owner has not looked at its [design](SECURITY_DESIGN.md#pointer-and-keyboard)** |
| Notifications of the phone on the computer | The same | Built, in the [full version](APP_CONTRACT.md#two-versions-for-phones) only, **not tried with a real phone, a Mac or Linux**. **The owner has not looked at its [design](SECURITY_DESIGN.md#notifications-of-a-phone)** |
| The screen of a computer live on a TV | The same | Built for Windows and Google Cast, **never tried with a real TV**. Only with one that was pretended, and with the receiver that Google publishes itself. **The owner has not looked at its [design](SECURITY_DESIGN.md#the-screen-on-a-tv)** |
| Vibration | The owner asked for it, with a switch for each part | Built, **never felt on a real phone**: how strong each one is still has to be judged with a hand |
| The same on a TV in another network | The owner asked for it, and to leave it out if it is not reliable | Built, through a paired computer near the TV. [Measured](CONNECTIVITY.md) in simulated networks, **never tried with two real ones or a real TV**. **The owner has not looked at its [design](SECURITY_DESIGN.md#a-tv-in-another-network)** |
| The screen of a phone live on a TV | The owner asked for it | Built for TVs with Google Cast, in both versions of the app. Tested with a pretended TV, **never with a real TV or a real phone**. **The owner has not looked at its [design](SECURITY_DESIGN.md#a-phone-on-a-tv)** |
| Punch on Android TV, so that no other device is needed there | The owner asked for it | Built. Driven in an emulator of a TV with the keys of a remote control. Never on a real TV |
| The phone on the computer: see and use its screen, and hear it | Asked for, to take the place of what Apple does between its own devices | Built for Android. Passed in an emulator. With a real phone, only the picture was seen, on Windows. **Never with a Mac or Linux.** It needs the [full version](APP_CONTRACT.md#two-versions-for-phones), which Play Protect blocks in some countries. **The owner has not looked at its [design](SECURITY_DESIGN.md#the-screen-of-a-phone)** |
| The same files for several paired devices at once | The owner asked for it | Built. Tested on one computer |
| One code to collect files from several people, or to give them some | The owner asked for it | Built for computers and phones. Tested on one computer, **never with several real people or phones**. The server takes 20 new connections a minute from one address, so a large group in one Wi-Fi has to come bit by bit. **The owner has not looked at its [design](SECURITY_DESIGN.md#one-code-for-several-people)** |

## Rules

- Nobody approves their own work. Work that went ahead without the owner's review says so.
- One worktree and one branch for each track. `main` changes only through a pull request, and only when every check passes.
- Each track edits only its own row, its own gate and its own section below.
- Say what was tested, what was only read, and what is assumed.
- Changes to `server/**` or `deploy/**` on `main` redeploy the public server. Mention this in the pull request.
- Never use a real `~/.punch` in tests. Set `PUNCH_HOME` to a temporary folder.

## The brief, checked against the code

Read at commit `eee33d4`. This table was read, not run.

| The brief says | The code says |
|---|---|
| Address lookup is disabled in `peer.rs` | True. It uses Iroh's minimal preset |
| `c127363` removed shell and stored access | True |
| The v0.9.2 shell starts a host shell with no sandbox | True for the `v0.9.2` tag. The version at `c127363^` is **different**: it needs a configured sandbox program and otherwise refuses. It also handles input line by line and blocks control characters, so full-screen programs would not work |
| Apps need to see file or port details before accepting | The library can already do it: `FileReceiver::open` and `ForwardGuest::open`. The simpler `PunchClient` calls and the sidecar ask for the decision first |
| Replace `native-tls` with `rustls` | It is used only for the connection to the signalling server (`tokio-tungstenite`), and brings OpenSSL to Linux and Android |
| Fonts are Cinzel and Courier Prime | Were named in the CSS, but not included in the dashboard. Since 31 December 2026 it has the fonts of the apps, and includes them |

## Findings that affect the plan

1. **Direct connections are not proven.** Nothing has been tested between two networks, and the PC used for development sits behind a NAT that Iroh cannot punch over IPv4 unless the other side is open. See [CONNECTIVITY.md](CONNECTIVITY.md).
2. **Public relays.** Hole punching depends on them too, not only the fallback. Iroh calls its public relays suitable for development and testing. Punch uses them by default. Needs a decision before a public release of the apps.
3. **The server cannot track paired devices as it is.** It has 9,000 slots, allows 1,000 sessions by default and drops a host after 24 hours. Finding paired devices needs something else (A1).
4. **One code, one purpose.** Files, ports, pipes and chat each use a separate code and connection. A1 has to decide how one paired device uses several of them. *Solved: paired devices need no codes, and the apps have one field for every kind of code.*
5. **Two keys for each phone.** Iroh's identity key is Ed25519. A key that needs a fingerprint for each use should be a separate P-256 key in Android Keystore.
6. **File names can hide their type.** Control characters are refused, but right-to-left marks are not.
7. **Received names collide.** If a file with that name exists, the transfer fails after it was accepted. *Solved for the apps and paired devices: both files are kept.*
8. **The Android app must not target Android 17 yet.** From target 37 on, it has to ask for `ACCESS_LOCAL_NETWORK`, or devices in the same Wi-Fi do not find each other. It targets 36.
9. **v0.10.0 is not released.** The newest download is v0.9.2, which cannot connect to the current server. App tests against the CLI need v0.10.0 or a build from source.

## Decisions

| Date | Decision |
|---|---|
| 29 December 2026 | Hole punching is the main purpose of Punch. Direct connections come first; the relay is a last resort |
| 29 December 2026 | Feature lists, design rules and the connectivity plan approved, with changes P1 to P13 |
| 29 December 2026 | "No stops": the security design is used without the owner's review, and pull requests are merged when all checks pass. The owner tests everything at the end |

## Open questions for the owner

| Question | Needed before |
|---|---|
| How the Android app is distributed: Google Play, F-Droid, a download, or several. Android's developer verification affects all of them | B2 |
| Which relays the public apps use, and who pays for them | First public release |
| Code signing for Windows, an Apple developer account, and where the update key is kept | C2 |

## Starting a track

Paste one message into each fork.

- **Track N:** You are Track N. Read `docs/apps/STATUS.md` and `docs/apps/CONNECTIVITY.md` on the latest `origin/main`, and follow sections 1 and 2 of the brief. Create a worktree on branch `feat/direct-first`. Start with N1 to N3, then stop and show me the measurements before changing how connections are made.
- **Track A:** You are Track A. Follow sections 1, 2 and 5. Create a worktree on branch `feat/paired-shell`. Start at A1. Do not start A2 until Track N's code is on `main`.
- **Track B:** You are Track B. Follow sections 1, 2, 4, 6 and 8. Create a worktree on branch `feat/android`. Start at B1.
- **Track C:** You are Track C. Follow sections 1, 2, 4, 7 and 8. Create a worktree on branch `feat/desktop`. Start at C1.

## Track notes

### Track N

29 December 2026. Everything in the plan is built except the real network tests (N4). The owner asked for all of it to be built first, and will test it in one go together with the app. Results and test steps: `CONNECTIVITY.md`.

- **Tested:** only between simulated networks, through Punch's own code. A normal router against a hard one now becomes direct by guessing a port. Two hard routers need IPv6 or an opened port.
- **Not tested:** any connection between two real networks, and changing networks during a session. The CI job `NAT lab` has not run on GitHub yet, only on Ubuntu under WSL. The optional address server in `deploy/discovery` starts, but has never been deployed.
- **Next:** the owner approves a pull request to `main`, which A2 waits for. Then N4.
- **Seen on the way, changed later:** the receiver saved its progress to disk after every 512 KB of a file, and waited for that. Now it does so once a second, next to the transfer. In the lab, an optimised build reached 14 to 19 MB/s with files in memory, and far less on the disk of WSL.

For other tracks:

- `punch_core::doctor::diagnose()` and `punch_core::path::history()` give an app the same facts as `punch doctor`. Both return data that can be serialized, without addresses.
- `SessionEvent::ConnectionEstablished` now also arrives for files and pipes, and again whenever the path changes.
- `SessionEvent::SeekingDirectPath` is new: show "Trying a direct connection". `ConnectionEstablished` follows.
- For the "direct only" setting (S12), use `PunchClient::with_direct_only` or `OperationContext::with_direct_only`. It is enough if one side asks. The local HTTP API has no field for it yet.
- Sessions of this version only work with the same version on the other side.
- Every new kind of session has to begin with the control stream, which `Hosting::next` and `Joined::connect` in `peer.rs` do. Go through them instead of using Iroh directly.
- Tests that open sessions must set `PUNCH_HOME`, or they write to the real `~/.punch`. `tests/common` has `setup()` for this. The file tests did not do so before.

### Track A

- **30 December 2026, A1.** [SECURITY_DESIGN.md](SECURITY_DESIGN.md) is written. A reviewer without the author's context attacked it and found 21 problems; the file lists them and what changed. The owner has not reviewed it.
- **30 December 2026, A2.** Pairing, permissions, removing and terminals work in `core/punch-core` (`internal/devices`) and the command line. [PAIRED_DEVICES.md](../PAIRED_DEVICES.md) explains them to users.
- **30 December 2026, A3.** Two AI reviewers read the finished code and found 3 high, 7 medium and 13 low problems. All but one low one are fixed. What was found and what remains is in [SECURITY_DESIGN.md](SECURITY_DESIGN.md#what-a3-found). The owner chose to go ahead without reviewing it.
- **30 December 2026, A4.** [APP_CONTRACT.md](APP_CONTRACT.md) says what B2 and C2 can rely on, screen by screen, and what each still has to build. In short:
  - `core/punch-app` does everything an app does without windows: sessions, questions, devices, ports with names, history, settings.
  - `apps/punch-app` is the frame: commands, question window or native dialogs, terminal page, tray, files from the dialog, by dropping, and from other Android apps. Its pages are only for testing and are **not** the approved design.
  - Every question that gives access gets its words from one place, `sheet.rs`, and no page can answer it.
  - A reviewer who did not write the code attacked it and found 9 problems, one of them high. All were fixed, or are listed as remaining risks.
  - **Three things differ from the approved mockups**, because the review showed that they could mislead: the warning is above the files and not below, risky files come first, and "Someone with your code" is now "The person who gave you this code".
  - Changed on the way: a terminal that was stopped now says so to the other side, instead of "may no longer do this".
- **Not tested:** two devices on two real networks, and anything with a real phone. The steps for a phone are at the end of the contract. Unlocking with a finger has only been compiled.

### Track B

- **29 December 2026, B1.** Three clickable mockups are in `docs/apps/mockups/mobile/`: M1 two actions, M2 devices first, M3 console. Open `index.html` to compare them. The research, the comparison and what was checked are in the `README.md` there.
- **The project owner approved M1 on 29 December 2026**, after asking for a shorter way to terminal, ports and chat and a clearer marker for the current tab. Both are in `m1.html`. M2 and M3 stay for reference.
- New rule from the checks: if an approval does not fit on the screen, its buttons come after the text, so nobody accepts before the risk has been on screen.
- Not checked: a real phone, TalkBack, the back gesture, the on-screen keyboard.

**30 December 2026, B2.** The Android app is built from M1. The owner has not reviewed it ("No stops"). It keeps the three differences of Track A. What differs from the mockup is in the [contract](APP_CONTRACT.md#android-mockup-m1).

What is there besides the screens: native question dialogs, extra keys for terminals, a foreground service with a notification that can stop what runs, a notification for questions that come while the app is not visible (it opens the question and cannot answer it), and a question before mobile data is used.

**Tested in an emulator (Android 15) in CI, with the real app** and the `punch` command as the other device, by `test/drive.ts` and `test/phone.ts`:

- **Commands and pages:** the main page can neither approve anything nor type into a terminal, a page that is gone gets no answers, nothing is loaded from the network, and another server needs a person.
- **Files:** receiving with a code over a direct connection, declining, sending what another app shared, the history, and the same key after a new start.
- **In the background:** a chat and a file of 200 MB go on, with a notification. Its button stops what runs. Without the permission for notifications it still works.
- **A question while the app is not visible** is a notification. A tap opens the question. Nothing is saved before that.
- **Paired devices:** pairing with a computer, giving it a permission, and a terminal on it with the extra keys. Going back asks before the terminal ends.
- **Leaving the app:** going back keeps it running, also after opening it with "Share". Throwing it away ends everything, and nothing of it stays.
- **Accessibility:** names for TalkBack on the first screen, large text with the keyboard open, and the buttons of a question in large text. Nobody listened to TalkBack.

**Tested in a browser with a pretended Rust.** `npm run phone-screens` opens 68 screens in four sizes, also with 200% text: nothing cut off, nothing too small to tap, a name for everything a screen reader needs. Then 29 tasks, such as typing a wrong code, going back, and the question about mobile data.

**Only read, not tried:** the question about mobile data in a native dialog; unlocking with a finger; what happens when Android itself removes the window; Android 11 to 14 and 16.

**Not tested:** any real phone. So: hours in the background, phones that end apps early, changing between Wi-Fi and mobile data, a restart of the phone, TalkBack used by a person, the usual keyboards with their suggestions, and the phone with the desktop app. The steps are in the [contract](APP_CONTRACT.md#test-on-a-real-phone).

A reviewer who did not write the code tried to break the notification, the dialogs and the bridge. They found no way to approve something without a tap on purpose. They reported 1 high, 2 medium and 4 low problems. All are fixed. The high one: after throwing the app away, its notification stayed and it opened empty.

The emulator then found four problems that neither the tests in a browser nor the review had shown. All are fixed:

- Going back from the first screen ended the app and what it was sending or receiving.
- A code that was typed stopped its own transfer as soon as the next screen opened. A fix after the review had caused this.
- A used code stood in the field again when the next code was to be typed.
- Android reported a crash each time the app was thrown away.

**Seen twice, then explained and fixed:** the page of a terminal closed by itself a second or two after the terminal had started. The terminal ended with it, so nothing stayed open. With the first key of a keyboard, Android gave the focus to the page and moved it to the first button, and the next key pressed "Stop". Now the page has the focus from the start, and the terminal takes it back. `test/phone.ts` still opens four terminals after new starts each time and writes to the log what has the focus.

**30 December 2026, what was marked "Later".** The owner asked for all of it. On the phone, scanning a QR code, staying reachable while the app is closed, the tile for that, whole folders, the clipboard, saved ports, pictures without asking, using a relay for one session only, and how much went through a port are built. What was used in the emulator, and what was not, is in the [test report](TEST_REPORT.md). Reviewers who did not write the code looked at scanning, at staying reachable, at folders and the clipboard, and at saved ports and pictures without asking. Problems of high or medium weight are fixed. The last one was about storage apps that make a new copy of a file each time it is opened: a large file in a folder was then read again for nearly every part of it. Now it is opened once to check it, and once to send it.

**Remaining risks**

- Staying reachable costs battery, and nobody has measured how much. Some phones end it anyway.
- Throwing the app away ends what runs, on purpose.
- Some phones end apps in the background although Android allows them to go on. Then the same code continues the transfer.
- On Android 11 and 12, screenshots of Punch are not possible, because nothing else keeps codes out of the list of recent apps.
- The debug app is signed with a test key and is not for daily use. How the app is distributed is still open.

### Track C

**29 December 2026, C1.** Three clickable mockups are in [mockups/desktop](mockups/desktop/README.md): D1 sidebar, D2 three panes, D3 compact. **The owner approved D1 on 29 December 2026.** C2 is below.

- Suggested, not decided: show running sessions and past activity on each device's page (from D2), and a `Ctrl+K` input as a Later feature (from D3).
- Tested in Chrome on Windows: every screen in normal and small windows, with 200% text, by keyboard alone and with reduced motion.
- Not tested: a screen reader, real macOS or Linux, the app's web views, and other people using them.
- For Track A: the mockups show four permissions (files, ports, chat, terminal), 10 and 60 minute limits, four verification words, and an unlock on the phone before a terminal request. All are examples until the security design decides.
- Needs work in `core`: one Receive box for every kind of code, and "Keep both" when a name exists.

**30 December 2026, C2.** The desktop app is built from D1. The owner has not reviewed it ("No stops"). It keeps the three differences of Track A.

What is there besides the screens: the question window, the sign while somebody controls this computer and Punch is not in front, a message when another program has Ctrl+Alt+K, the tray menu, starting with the system (off at first), "Send with Punch" in the menu of files on Windows, and unsigned installers as artifacts of the job `Unsigned installer`.

**Tested on Windows, in the real app.** `test/pair.ts` lets two debug builds on one PC use everything with each other, through their own pages: pairing and comparing the words, permissions, two files to a device, a code, declining, closing a question, chat, a shared port, a terminal, watching it, the sign (also closed, and hidden by another program), stopping with the sign and with the shortcut, another program that has the shortcut, taking a permission away, starting with the system on and off, clearing the history and removing a device. It also runs in CI.

**Tested in Chrome with a pretended Rust.** `npm run screens` opens every screen in up to four sizes, also at 480 by 400 and with 200% text: contrast, sizes of buttons, names for screen readers, nothing cut off, everything reachable with Tab and the focus visible, and whole tasks with the keyboard alone.

**Tested in CI only.** That it builds, passes its unit tests, installs, starts and can be removed on Windows, macOS and Linux.

**Only read, not tried:**

- The tray menu. Its words are unit tested. Nobody has clicked it in a test.
- The sign on other virtual desktops of Windows, over full screen apps on macOS, and on Wayland.
- The dialogs for files and folders, and dropping files onto the window. The tests hand files over with `--send`.

**Not tested:** a screen reader, any use on a real Mac or Linux desktop, several screens, two computers on two networks, and the phone with this app.

A reviewer who did not write the code tried to break the question window, the tray and the sign. No way was found to approve something without a person, to send an answer to the wrong question, or to make Stop fail. They reported 3 medium and 7 low problems, all about other things. Of the medium ones, all about the sign:

- It was not checked once it existed, so another program could hide it. Fixed and tested. The same fix covers other virtual desktops, which nobody has tried.
- On macOS, Cmd+H and full screen apps could hide it. Fixed, but nobody has tried it on a Mac.
- On Wayland it cannot stay above other windows. That cannot be fixed, see the risks.

Also fixed: a burst of work after hours without a terminal; questions that stayed open after lost events; clicks lost in the tray menu; two crashes at the start. The other low ones are among the risks.

**Remaining risks**

- On Wayland, no program can keep a window above others or have a shortcut from the background. The sign is in the task bar there, and the settings say so. The main window and the tray menu can still stop everything.
- A terminal that `punch listen` of the command line gives shows in that command, but not in the app: no sign and no shortcut. Stopping all terminals in the app ends it too.
- On macOS, the lock that allows only one Punch is a file in `/tmp`. Another account on the same Mac could keep Punch from starting.
- On macOS, Cmd+Q ends Punch without asking, also while something runs.
- Whoever controls the terminal can do what the account can, also close Punch and its sign.

**Found by the tests with the real app, in shared code, and fixed** ([pull request](https://github.com/MannanSaood/Punch/pull/31)): no terminal opened in a real build, because xterm does not expect a frozen `Object.prototype`; and the first message of each chat was missing on both sides.

**30 December 2026, what was marked "Later".** The owner asked for all of it. It is built, and the owner has not reviewed it ("No stops").

| What | Pull request |
|---|---|
| QR codes beside every code | [39](https://github.com/MannanSaood/Punch/pull/39) |
| Whole folders | [43](https://github.com/MannanSaood/Punch/pull/43) |
| Sending the clipboard, with a button or a shortcut | [46](https://github.com/MannanSaood/Punch/pull/46) |
| "Send with Punch" on macOS and Linux, and for folders on Windows | [48](https://github.com/MannanSaood/Punch/pull/48) |
| Saved ports, and files of a paired device without asking | [49](https://github.com/MannanSaood/Punch/pull/49), together with Track B |
| "Use the relay once" in the terminal window, and a warning before a terminal is allowed. Both were missing compared with D1 | [50](https://github.com/MannanSaood/Punch/pull/50) |
| Updates, off until there is a key | [51](https://github.com/MannanSaood/Punch/pull/51) |

Every screen of D1 was compared with the app again. Apart from the two parts in pull request 50, nothing that is planned was missing.

**Reviews.** Agents who did not write the code looked at whole folders, the clipboard, saved ports with files without asking, and the updater. No problem of high weight was open at the end, and everything of medium weight is fixed. The last fixes of the updater were not looked at again.

What was tested, and what was not, is in the [test report](TEST_REPORT.md#functions-two-desktop-apps). The main gaps: nobody has clicked the menus of the file managers, no real update was ever installed, and `release.yml` has not run with the new jobs.

**New remaining risks** are in [SECURITY_DESIGN.md](SECURITY_DESIGN.md). The ones to know:

- Whoever has the key for updates can install programs on every computer with Punch. It cannot be replaced in installed apps.
- A device that may send pictures without asking can fill the disk with up to 1 GB a day, and what it sends is not checked for harmful contents.
- Text that somebody accepts for the clipboard can be a harmful command.

**For whoever continues:** worktrees that share one `CARGO_TARGET_DIR` can test the code of another branch, because cargo only compares times. Touch the sources first, or give each its own folder.
