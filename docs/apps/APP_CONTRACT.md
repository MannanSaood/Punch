# App contract

What the Android app (track B2) and the desktop app (track C2) can rely on, and what each of them still has to build. If something here is wrong or missing, change it in a small pull request of its own, not inside a screen.

Last checked against the code: 30 December 2026.

## Where things are

| Place | What it is | Who changes it |
|---|---|---|
| `core/punch-app` | Everything an app does, without any window: sessions, questions, devices, history, settings. Has its own tests | Track A, or a small separate pull request |
| `apps/punch-app/src-tauri` | Connects that to Tauri. `commands.rs` and `pages.rs` are for both apps | Separate pull request |
| `apps/punch-app/src-tauri/src/desktop.rs`, `desktop/` | Windows, dialogs, the shortcut, the tray, the sign, starting with the system | C2 |
| `apps/punch-app/src-tauri/src/android.rs`, `gen/android` | The Kotlin bridge, manifest, native dialogs | B2 |
| `apps/punch-app/src/shared` | `api.ts` (all commands), `types.ts`, `state.svelte.ts`, `format.ts`, `theme.css`, the page of a terminal | Separate pull request |
| `apps/punch-app/src/desktop` | The desktop screens, the question window and the sign | C2 |
| `apps/punch-app/src/mobile` | The Android screens. All their words are in `text.ts` | B2 |

```powershell
cd apps/punch-app; npm ci; npm run tauri dev
```

Set `PUNCH_HOME` to a temporary folder and `PUNCH_KEY_STORE` to `file` first, so that a test does not touch your real devices.

## Rules that a screen must not break

1. **The main page never approves anything.** Accepting files, ports, chats, terminals and pairing, giving permissions, removing a device and clearing the history are questions. Rust opens them outside the page: a window of its own on the desktop, a native dialog on Android. The main page only gets to know that a question is open. Do not try to rebuild the accept screens of the mockups inside the main page.
2. **Every question comes from `core/punch-app/src/sheet.rs`.** It has the words, the order and which answer is the safe one. Design the window or dialog around it, and do not write other words.
3. **Call Rust only through `src/shared/api.ts`.** On Android it adds the secret that shows which page is calling.
4. **Every new command** has to be in `commands.in`, `commands.rs`, `lib.rs` and one file in `capabilities/`, and starts with `only(Page::…)`. A test fails otherwise.
5. **Names, file names, messages and output are text from strangers.** Show names only through `visible()` or `ending()`. Never use `{@html}`, `innerHTML` or an attribute that takes a link or code.
6. **Nothing is loaded from the network.** The content security policy blocks it. Do not loosen it. Fonts and icons are packaged.
7. **A terminal and the touchpad have pages of their own** (`terminal.html` and `pointer.html`, which only Android has). Do not show anything else from another device there, and do not put a terminal into the main page.
8. **Use the words of [DESIGN.md](DESIGN.md)** for connections. `connection()` in `format.ts` has them.
9. **A question never puts the focus on yes**, keeps the warning directly below the title, and waits 0.7 seconds each time it gets to the front. Keep all three when you design it.
10. Closing, timing out or losing a question always means no.

## Commands

All are in `src/shared/api.ts` with their types. Each throws a `Problem` with a `code` to decide by and a `message` that can be shown as it is.

| Function | What it does |
|---|---|
| `listen({overview, event})` | Everything that is there now, then every change. Call it once |
| `chooseFiles()`, `unpick(id)` | The file dialog of the system. The page gets a number, a name and a size, never a path |
| `chooseWholeFolder()` | The same for a folder to send. In `file.folder` are the number of files, the riskiest paths and how many links stay here. In Rust, `App::pick_folder(Folder)` takes one: `Folder::scan(path)` for a real path, or `Folder::new(name, files, empty, left_out)` with a function to open each file. Android does the second |
| `send(files, to, copies)` | Sends picked files. `to` is a code or a device. `copies` (1 to 100) is for a code |
| `openCode(code)` | Any code: files, a port, a chat or pairing. The session tells what it became |
| `sharePort({port, protocol, name, to, uses})` | Shares a port with a code, or offers it to a device |
| `usePort(device, port, localPort)` | Opens a port that a paired device shares |
| `savePort(session, name)`, `openSaved(id)`, `forgetPort(id)` | Keeps the port that a `use_port` session with a paired device uses, under a name. The list is in `settings().saved_ports`. Opening one is the same as `usePort`: the other device decides again. If it is open already, the number of that session comes back |
| `openPort(session)` | Opens that port in the browser |
| `chat(to)`, `say(session, text)`, `messages(session)` | Chat. Kept in memory only |
| `sendClipboard(device)` | Sends the text on the clipboard here to the clipboard there. Call it from a click: on computers it is refused while no window of Punch is in front. Rust reads the clipboard, so the page never gets the text. The session has the kind `send_clipboard`, and `receive_clipboard` on the other side, which is only reached if `Options.clipboard` can put text there. On Android it can, up to 512 KB, and the text is marked as sensitive. Where `thisDevice().can_paste` is `false`, do not offer the permission |
| `ring(device)` | Makes a phone ring that gave the permission `find`. It returns once it rings. `look()` tells its `battery` too |
| `sendOffered(id, device)`, `forgetOffered(id)` | Text or a link that another Android app shared with Punch. `offered` in the overview, and the event `offered`, say that it is there. Only the latest one is kept |
| `setClipboardKey(device)` | Computers only: which device gets it with the shortcut. Choosing one opens a question, and `false` means that nothing was changed. `null` turns the shortcut off |
| `askSharedClipboard(device)`, `denySharedClipboard(device)` | Copy on one, paste on the other. Turning it on opens a question, and `false` means that nothing was changed. It also allows text at all. `unasked_text` of the device says whether it is on. Computers notice what is copied by themselves, except on Linux, where `desktop().shares_copied` is `false` |
| `askNotifications(device)`, `denyNotifications(device)` | Android only: that computer gets the notifications of this phone. Turning it on opens a question. `notified` of the device says whether it is on. The computer needs the permission `notifications` too, and shows them as those of the system. No page ever gets one |
| `mayReadNotifications()`, `openNotifications()` | Android only: whether Android lets Punch read them, and its switch for that, which only a person can turn on |
| `feel(part, what)`, and `pointer.feel` on the page of the touchpad | Android only: the finger feels something. Pages always call it, and Rust does nothing if `settings().haptics` says that this part is off |
| `shareCopied()` | Android only, when the window comes to the front: looks for text that was copied in the last two minutes. The page never gets it |
| `renameDevice(device, name)` | Calls a paired device something else, only here. Nobody is asked. Fails if another one has this name. `called_itself` of a device says what it called itself, if that is different |
| `pair()` | Makes a code to pair with. To type a code, use `openCode` |
| `openTerminal(device)` | Opens the page of a terminal |
| `openPointer(device)` | Android only: opens the page with the touchpad of a computer that gave the permission `control`. Only that page has `pointer.start()` and `pointer.act(action)`. `paused` of the session means that Punch asks something there and ignores everything until then |
| `openTv()` | Computers only: opens the window `tv.html`, which shows this computer on a TV. Only that page has `tv.*`. A TV with `through` is in another network, and that paired device passes everything on. It captures the screen itself, and closing it ends everything. Offer it only if `canCast()` says so |
| `findTvs()` | The TVs with Google Cast here and near paired devices. Takes some seconds, and only looks. Those devices stop looking 20 seconds after the last call |
| `showOnTv(id)` | Phones only: a session of the kind `tv`, which shows this phone on one of these TVs. Punch asks (`Ask::Tv`), and then Android. `guest` has the name of the TV once it is connected. Fails with `busy` while a TV or a computer has the screen already |
| `openPhone(device)` | Computers only: opens the window `phone.html` with the screen of a paired phone, which asks there. Only that page has `phone.*`. A message that starts with 0 or 1 is a picture, and the page has to call `phone.seen()` once each one is drawn, or the phone waits. With a 2 it is 20 ms of sound. Offer it only if `canSee()` says so and `look` has the permission `phone` |
| `openFingers()` | Phones only: opens the settings of Android where a person can let Punch touch the screen. `touches` of a session says whether that is so, and `types` whether the phone can be typed on from a computer |
| `openMedia(device)`, `pressMedia(session, key)` | The keys for music and video of a computer that gave the permission `media`. Use `Remote` in `remote.svelte.ts`, which connects with the first key. These sessions are in `Punch.media`, and not in `Punch.sessions` |
| `sendToAll(files, devices)` | Picked files for several paired devices. Each gets a session of its own. Returns the `group` that they have in common |
| `collect()`, `handOut(files)` | One code for several people, who send files here or get the picked ones. Returns the id of the session with the code (`collect` or `hand_out`), which is also the `group` of everybody who comes. That session ends when the code does, and the others go on. Every person is a question of its own (`Ask::Files` with a `guest`, or `Ask::LetIn`), one after the other |
| `joinGroup(session, name, files)` | For whoever entered such a code: their session is `joining` then. `files` is empty for somebody who gets some. What a name may be is checked in Rust |
| `stop(session)`, `stopAll()`, `stopTerminals()` | Always possible, without a question. The last one also ends the control of the pointer |
| `retry(session)` | Sends the same files again to the same device |
| `relayOnce(session)` | For a session with `can_relay`: a native question, and then the same starts again with a relay allowed for that session only. The setting stays. `null` means that the person said no. Terminals only have it on their own page: `terminal.relay()`, which tells the page that takes its place |
| `dismiss(session)` | Takes something that is over off the list |
| `desktop()`, `setAutostart(on)` | Computers only: whether there is a tray, starting with the system, and whether Ctrl+Alt+K works, is taken, or cannot work. The same for the clipboard: `clipboard_to` is the device, `clipboard_shortcut` whether Ctrl+Alt+Shift+V works |
| `update()` | Computers only. Looks for a new version, asks in a window of its own, installs it and starts Punch again. Answers only if Punch still runs: `newest`, `kept`, or `by_hand` with the version, if a package manager has to do it. `desktop().updates` says whether that is possible: `off` without a key, `by_hand`, `works`. `desktop().newer` is a version that was found. The setting `look_for_updates` looks after each start and once a day, and only says so. For a minute after a no, it fails with `busy` |
| `watched()` | What a controlled computer showed last. New text comes as the event `watched` |
| `devices()`, `online()`, `look(device)` | The list, who is reachable now, and what this device may do there |
| `askPermissions`, `askUnattended`, `askUnaskedFiles(device)`, `askHosting`, `askRemove`, `askClearHistory` | Open a question. They return `false` if nothing was changed |
| `deny(device, permission)`, `denyUnattended(device)`, `denyUnaskedFiles(device)`, `stopHosting()` | Taking something away needs no question |
| `thisDevice()`, `setName(name)`, `setTerminalLimits(idle, max)` | This device. Longer limits open a question |
| `services()` | Programs that run here and their ports, for "Share a port". Takes up to a second |
| `history()`, `checkNetwork()` | The lists for these screens. The check takes several seconds |
| `settings()`, `changeSettings({…})`, `chooseFolder()` | Settings. Another server or relay, or turning `direct_only` off, opens a question, and `false` means that nothing was changed. `relay` counts from the next start |
| `showSaved(session, index)` | Desktop: shows the file in its folder. Android: opens the list of downloads |
| `copy(text)` | Copies. Call it from a click |
| `shareCode(session)` | Android only: the share menu with the code |
| `pasteCode()` | Android only: the code that was copied. It throws if the clipboard holds anything else, which the page never sees |
| `qrPath(code)` in `qr.ts`, `<Qr code={…} />` | Draws the QR code of a code, without the network. It holds `PUNCH:` and the code, nothing else. Always dark on light, with the edge that scanners need, so do not cut or colour it. What a camera reads goes to Rust, to `PairingCode::from_qr`, which refuses everything that is not exactly that. Then use the result like a typed code |
| `scanCode()` | Android only: opens the camera outside the page and gives the code that it saw, or `null` if the person closed it. The page never sees a picture or any other text |
| `edges()` | Android: how high the status bar is and where the camera in the screen is. The main page draws behind both from then on. All zero on the desktop |
| `isMetered()` | Whether the network costs money now. Always `false` on the desktop |

## States of a session

`session.state.is` is one of these. A session never goes back from an end state.

| State | Meaning | Show |
|---|---|---|
| `preparing` | Files are read once, or something is being opened | "Checking the file" or "Checking the folder" |
| `code` | `state.code` can be used now | The code, "Waiting for the other device" |
| `calling` | Looking for a paired device | "Looking for …" |
| `asking` | A person on the other side has to say yes | "Waiting for approval" |
| `joining` | With a code for several people. Without a `group`, it is the person here who has to type a name: `joinGroup`. With one, it is somebody who came, and `guest` is empty until they said who they are | Their name, once it is there |
| `question` | A question is open **here**, outside this page | That there is a question |
| `trying` | A direct connection gets a few seconds | "Trying a direct connection" |
| `running` | It works. `connection` is `direct` or `relay`, and can change at any time | Progress and connection |
| `lost` | The connection is gone, `state.code` still works | "Connection lost" and the code |
| `done`, `stopped`, `declined` | Over | |
| `failed` | Over. `state.error` says why | `state.error.message` |

`openCode` starts with the kind `open`. It changes to `receive`, `use_port`, `chat` or `pair` once the other side answered.

### Problems worth a screen of their own

| `code` | Screen in the mockups |
|---|---|
| `invalid_code` | Said below the field, before anything is sent |
| `wrong_code`, `cancelled_code` | "That code is not correct" |
| `nobody_waiting`, `busy_code` | "Nobody is waiting on that code" |
| `offline` | "You are offline" |
| `not_reachable`, `needs_permission`, `not_allowed`, `busy` | On the page of the device |
| `busy` from a change of settings or terminal limits | In the settings. They changed while the question was open, so nothing was saved: show the current values |
| `no_direct_path` | "No direct connection" |
| `other_is_older`, `other_is_newer` | Says which side has to update |
| `cannot_host` | Terminals of this computer cannot be turned on |

## Android mockup M1

| Screen | How |
|---|---|
| Home, First start, Something running | `Punch.sessions` that are not over |
| Offline | `navigator.onLine`, or the problem `offline`. `Punch.online` is about paired devices only |
| Choose files | `chooseFiles`. Read `size` and `about` from each file |
| Shared from another app | `Punch.picked` is filled by itself, also when the app was closed before |
| Checking the file | State `preparing` |
| Code, Code for a port, Code for a chat | State `code`, `copy`, `shareCode`, `stop`. Fingerprints are in `session.files` |
| Mobile data warning | `isMetered()` and `settings().warn_mobile_data`, before `send`. For receiving, the size is only known in the question: `sheet_on_mobile_data()` in `sheet.rs` says it there |
| Enter a code, Wrong code, Nobody waiting, Checking the code | `openCode`, then the problems above and the state `calling` |
| Accept (all kinds), Name already exists, Accept a port, Remove device, compare words, permissions | Native dialogs from `Question.kt`. Choosing between several files works. The buttons come after the text, so that the risk was on the screen before anybody accepts |
| Trying a direct connection, Direct, Through a relay, Done | States and `progress`. Speed and time left: work them out from `progress` |
| Direct only: refused | Problem `no_direct_path`. If `can_relay` is set: "Use a relay this once" (`relayOnce`). It is not set if the other device is the one that wants only direct connections, or if no relay is used at all |
| Connection lost | State `lost`. The other device enters the code again. "Discard" is `stop` |
| Devices, No devices, One device | `Punch.devices`, `online()`, `look()` for what this phone may do there. "Words compared on" is `paired_at` |
| Pair: enter code | `openCode`, or `pair()` for "Show a code instead" |
| Needs approval | State `asking` while pairing. Nothing is stored before both sides said yes, so there is no half-paired device in the list |
| Terminal: Choose a computer | `devices()` and `look()`: computers whose `permissions` contain `terminal` |
| Unlock | The system asks, with the name of the computer. Comes by itself after `openTerminal` |
| Waiting for approval, Terminal, Stopped by the computer | `terminal.html`. The extra keys are in `keys.ts`. Android uses its own page, `src/mobile/Terminal.svelte` |
| Ports, Port open | `look()` for each reachable device, `usePort`, `openPort`. `traffic` is how much went through. Saved ports are above those that are offered; the name is given on the page of the port, below "Open it often?" |
| Pictures without asking | A switch below "Files" on the page of a device: `askUnaskedFiles`, `denyUnaskedFiles`. What came that way is told in a silent notification (`Arrivals` in `notice.rs`), on its page (`session.unasked`) and in the history |
| Share a port, Port shared | `sharePort`, `streams` is the number of connections, and `traffic` how much went through both ways, about once a second. With a paired device it counts all of its connections since the port was shared |
| Chat, Chat: other side left | `chat`, `say`, `Punch.messages`; over means the other side left |
| History, No history | `history()`. Load it again when a session ends |
| Settings | `settings`, `changeSettings`, `setName`, and `reach`, `setReach`, `openBattery` for [staying reachable](#staying-reachable). The folder is always Downloads/Punch, so "Save files in" is only a text |
| Network check | `checkNetwork()` |
| Local network permission | **Not needed yet.** The app targets Android 16. From target 37 on, the permission `ACCESS_LOCAL_NETWORK` has to be asked for, or devices in the same Wi-Fi are not found |
| Notification | `Keeper.kt` and `Notices.kt`. See [below](#when-the-app-is-not-visible) |

**B2 built all of it**, in `src/mobile`. Different from the mockup:

- Added: "Clear history", and "List chats in the history" in the settings.
- Also added, because it came later: scanning a QR code, whole folders, the clipboard, staying reachable and its tile, saved ports, and pictures without asking. None of it is a new button on Home.
- Going back from a terminal asks first, because it ends the terminal and a swipe is quickly made.
- The grain in the background cannot follow the battery saver, because a page is not told about it. It follows "reduce motion" and high contrast.

## Desktop mockup D1

| Screen | How |
|---|---|
| Home, first start | `history()` for "Recent", `openCode` for the field |
| Drop files | `Punch.dragging`, then `Punch.picked`. Works on the whole window. Pages never see a path |
| Send: compose, checking, code, asking, trying, sending, lost, done, failed | `picked`, `send`, states. "Remove" on a file is `unpick` |
| Receive | `openCode`, states and problems |
| Accept a file, several files, a port, a chat, a terminal | The question window, `src/desktop/Question.svelte` |
| Devices, one device | As in M1. "What … may do here" is `device.permissions`: turning on is `askPermissions(device, [permission])`, turning off is `deny` |
| Pair: code, words, permissions | `pair` or `openCode`. Words and permissions are two questions, one after the other |
| Ports: choose, share, shared | `services()` for the list with names, `sharePort`, `stop` |
| Ports of other devices | `look()`, `usePort`, `openPort` |
| Terminal: choose, waiting, live, ended | `openTerminal` opens a window with `terminal.html`. The main window only has the list and "Active now" |
| Somebody uses this computer (watch) | Kind `hosted_terminal` in state `running`. `watched()` once, then `Punch.onwatched`. **Show it with `textContent` or an xterm without input** |
| The red bar "… controls this computer" | The same session, on every page, with `stopTerminals()` |
| Chat | As in M1 |
| History with filters | `history()`, filter by `kind` |
| Settings | "Start Punch when I log in" is `setAutostart`. "Try a direct connection before sending" is always on, so leave the switch out |
| Network check | `checkNetwork()`; `copy` for "Copy result" |
| Active now | Sessions that are not over |
| Tray menu | Done, in `desktop/tray.rs`. It never shows a code |
| The sign: somebody controls this computer, and the window is not in front | Done. A page of its own (`sign.html`) that can only stop them or show the main window |
| "Send with Punch" in the menu of files | Done. Windows: the installer, for files and folders. macOS: a service in `Info.plist` and `desktop/service.rs`. Linux: the `.deb` has entries for Dolphin, Nautilus, Nemo and Thunar ("Send To"); an AppImage installs nothing. `punch-app --send <files>` works everywhere |
| Quit while something runs | Done, in `desktop.rs` |
| Ctrl+Alt+K | Done. Registered only while somebody controls this computer, and tried once at the start. If another program has it, the main window, the settings and the sign say so, and Punch tries again until it is free. Not possible on Wayland, which they say too |

**Built, but switched off:** updates and signed installers. They need keys that only the owner can provide: [DESKTOP_RELEASE.md](DESKTOP_RELEASE.md). Until then, Settings says that Punch cannot look for updates yet.

While a mocked page is enough, `npm run screens` looks at every desktop screen in Chrome with a pretended Rust. `test/pair.ts` lets two real apps use every feature with each other (Windows, debug build).

## Android bridge

`Bridge.kt` can be called by Rust only. It has no permission entry, so Tauri refuses every page. It has what needs a window. Everything else is in `Phone.kt`, which Rust calls directly (`phone.rs`), because Tauri and its plugins do not exist while there is no window.

- **Files to send** are opened from their content address and handed to Rust as an open file. Anything that is not a normal file is copied to the cache first and removed at once.
- **Received files** arrive in the private folder of the app, then move to Downloads/Punch. While that happens they need twice the space. The system adds a number if the name exists; `session.saved` has the final name. If a file cannot be moved, for example because the phone is full, it stays in the private folder, the session says so, and the app tries again at its next start.
- **The key of the device** is encrypted with a key from Android Keystore, and in no backup. If Android loses that key, the app says so and does not make a new one quietly.
- **Unlocking** uses a second key that signs once for each finger, face or screen lock. A phone without a screen lock can pair, and the computer then says that nobody proved to be there.
- **No other app can cover a question** from Android 12 on. Before that, taps through another window are ignored.

### Two versions for phones

**The basic version is the normal one.** It can show the phone on a TV. But no computer can see or use its screen, and it does not read notifications. **The full version** can do both. Only to see the screen from a computer would work in the basic one as well, and the owner found that pointless, so it is not offered.

- **Why:** using the screen and reading notifications need something that Android calls accessibility and notification access. In some countries, Google Play Protect [blocks every app](https://developers.google.com/android/play-protect/warning-dev-guidance) that asks for one of them and comes from a browser, a chat or a file manager. On 2 January 2027 it blocked the full version on the phone of the owner, and let the basic one in. People should not have to turn off Play Protect for Punch.
- **The code is not in the basic version**, and not only turned off. `src/full` has `Fingers.kt`, `Mirror.kt`, their texts and their part of the manifest. `src/basic` has two files in their place that do nothing. Build the full version with `PUNCH_FULL=1`.
- Everything that depends on it asks `ThisDevice::basic`. A page then offers neither, and Rust refuses both, whoever asks.
- **Same name, same key:** the full version goes over the basic one and keeps devices and settings, and the other way round. Both have to be signed with the same key for that.
- CI looks into the manifest of every `.apk` for the two permissions, runs the whole test with the basic version, and puts the full one over it for what only that one can do.
- **Still open:** how people in those countries can get the full version. A store would be one way, and needs the owner.

## When the app is not visible

- **What runs goes on**, as a foreground service of the type `connectedDevice`, with a notification that says what runs and can stop it. The words are in `core/punch-app/src/notice.rs`: never a code, and no names while the phone is locked.
- **The phone does not sleep** while something moves or is open. While a code waits for somebody, it may.
- **Paired devices reach the phone** while the app is visible or something runs, and for 10 seconds after that. With [staying reachable](#staying-reachable), always.
- **A question** that comes meanwhile is a notification of its own. A tap opens the app with the question. Nothing in a notification can answer it, and no answer means no.
- **Throwing the app away** from the list of recent apps ends everything, and tells the other side. With staying reachable, only the app itself stays, so that paired devices can still ask.
- **If Android removes the window** while the app is in the background ("Don't keep activities" in the developer settings does that), Punch ends as if it was thrown away. It opens empty the next time.
- **Going back** from the first screen only leaves the app. What runs goes on.
- **Without the permission for notifications**, what runs goes on, but the phone does not show it. Nobody sees a question that comes while the app is closed, so it ends as a no after 5 minutes. Punch asks for it once, when the first thing starts.

### Staying reachable

Off at first. Paired devices then reach the phone while Punch is closed, and after a restart of the phone or an update of the app.

- **Turning it on** opens a native question (`Ask::StayReachable` in `sheet.rs`) that says what it costs: more battery, and the server learns when the phone is online. Turning it off works at once: in the settings, with the tile, or with the button in the notification.
- **The notification** stays as long as it is on, and says whether the phone is connected. From Android 14 on, a person can swipe it away; staying reachable goes on, and the settings and the tile still show it. Its words are in `strings.xml`, because Android wants to see them before Rust runs.
- **There is one process and one app in it**, with or without a window. The service starts Rust, and a window joins it later. That is why `android.rs` keeps everything that has to go on outside the window.
- **A question** without a window is a notification. A tap opens the app with the question. Nobody answers in 5 minutes: no.
- **The phone may sleep.** Punch does not keep it awake just to be reachable. How fast a call comes through while the phone lies still depends on Android and the phone. If Android limits the battery use of Punch, the settings say so and open the list where that can be changed.
- **The tile** in the quick settings shows whether it is on. Turning it on needs an unlocked phone, and the first time the question in the app. If Android does not let the service start from there, the app opens.
- **If Android refuses to start it** after a restart, a notification says that Punch is not reachable. After "Force stop" in the settings of Android, nothing starts until somebody opens the app, or maybe the quick settings with the tile.

## Limits that remain

- A script that got into the main page could send files that are already picked, share a port with a code, read and write open chats, and turn off the list of what the app did. None of that has a question of its own. Terminals that this computer gave are always listed. The content security policy is what has to stop such a script.
- On Android 11 and 12, the only way to keep a code out of the list of recent apps also forbids screenshots of Punch.
- Some phones end apps in the background although Android allows them to go on. Punch cannot prevent that. Then the connection is lost, and the same code continues the transfer.
- iOS is not prepared at all.

## Tests

| Command | Checks |
|---|---|
| `cargo test -p punch-app` in `core` | The app without windows, between two "devices" |
| `cargo test` in `apps/punch-app/src-tauri` | Every command is declared, checked and given to one page |
| `npm test`, `npm run check` in `apps/punch-app` | Names, sizes, terminal keys and types |
| `node test/phone-screens.ts` in `apps/punch-app`, after `TAURI_ENV_PLATFORM=android npm run build` | Every Android screen in a browser, with `fake.js` instead of Rust: in four sizes and with 200% text, nothing is cut off, too small to tap or without a name. Then typing codes, going back, mobile data and terminal keys |
| `node test/drive.ts …` | The real app: what pages may do, receiving, declining, and on Android sending a shared file and everything in `test/phone.ts`: screens, background, notifications, pairing and a terminal. CI runs it on Windows and in an Android emulator |

## Test on a real phone

**Not done yet: no phone was connected.** Take the app from the newest run of the workflow "Apps" on `main`: open the run, and download `android-debug-apk` at the bottom, or `android-full-debug-apk` for the [full version](#two-versions-for-phones). Or build it, with USB debugging on:

```powershell
cd apps/punch-app; npm ci; npm run tauri android build -- --debug --apk --target aarch64
```

```powershell
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

It is a debug build, signed with a test key. Remove it before you install a real release.

Use a `punch` built from the same commit on the PC (`cargo build --release -p punch-cli` in `core`), or the desktop app.

1. **Receive:** on the PC, `punch send photo.jpg`. In the app, tap Receive, type the code, tap Continue, then Accept. The photo has to be in Downloads/Punch and open.
2. **Send:** in the Gallery, share a photo with Punch, then tap "Get a code". On the PC, `punch receive CODE`.
3. **Large file:** send 2 GB both ways with the screen on. Compare with `Get-FileHash`.
4. **Background:** start the 2 GB again, press the home button and lock the phone for 10 minutes. The notification has to show the progress, without the name of the file on the locked screen. The file has to arrive.
5. **Change the network:** in the middle of a transfer, turn Wi-Fi off, so that the phone uses mobile data. It has to go on, or say that the connection was lost and continue with the same code.
6. **Pair:** on the PC, `punch pair`. In the app: Devices, "Pair a device". Compare the words. The phone needs a screen lock.
7. **Question in the background:** on the PC, allow files, and wait with `punch listen`. On the phone, open a chat with a code and leave the app. On the PC, `punch send photo.jpg --to PHONE`. A notification has to come. Tap it, and answer.
8. **Terminal:** on the PC, allow it with `punch devices allow PHONE terminal` and `punch devices terminals on`, and wait with `punch listen`. In the app, tap Terminal. The phone has to ask for the finger and name the PC, and the PC has to say that the phone was unlocked. Type with your usual keyboard, also with its suggestions, and try Ctrl and C, Tab and the arrows.
9. **Remove** the phone on the PC while the terminal is open. It has to end within about a second.
10. **Throw the app away** from the list of recent apps in the middle of a transfer. The PC has to say that the other side left. That list must never show a code.
11. **Restart the phone.** Punch must not start by itself. Open it: the paired PC has to be there.
12. **Stay reachable:** turn it on in the settings, throw the app away, lock the phone and leave it for an hour. On the PC, `punch send photo.jpg --to PHONE`. Write down how long the notification takes. Then restart the phone, unlock it once, and send again without opening Punch. Look at the battery use of Punch after a day.
13. **The tile:** add "Stay reachable" to the quick settings. Turn it off on the locked phone, and on again. That has to ask for the unlock.
14. **TalkBack:** receive a file with it, without looking.
15. Do 1 and 2 again with the phone on **mobile data**. Punch has to ask first. Write down whether it says "Direct".
