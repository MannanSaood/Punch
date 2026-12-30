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
| `apps/punch-app/src/mobile/Main.svelte` | The mobile screens. Now only a test page | B2 |

`src/shared/Bench.svelte` is a plain test page with every function on it. **It is not a design.** Delete it once both apps have their own screens.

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
7. **A terminal has a page of its own** (`terminal.html`). Do not show anything else from another device there, and do not put a terminal into the main page.
8. **Use the words of [DESIGN.md](DESIGN.md)** for connections. `connection()` in `format.ts` has them.
9. **A question never puts the focus on yes**, keeps the warning directly below the title, and waits 0.7 seconds each time it gets to the front. Keep all three when you design it.
10. Closing, timing out or losing a question always means no.

## Commands

All are in `src/shared/api.ts` with their types. Each throws a `Problem` with a `code` to decide by and a `message` that can be shown as it is.

| Function | What it does |
|---|---|
| `listen({overview, event})` | Everything that is there now, then every change. Call it once |
| `chooseFiles()`, `unpick(id)` | The file dialog of the system. The page gets a number, a name and a size, never a path |
| `send(files, to, copies)` | Sends picked files. `to` is a code or a device. `copies` (1 to 100) is for a code |
| `openCode(code)` | Any code: files, a port, a chat or pairing. The session tells what it became |
| `sharePort({port, protocol, name, to, uses})` | Shares a port with a code, or offers it to a device |
| `usePort(device, port, localPort)` | Opens a port that a paired device shares |
| `openPort(session)` | Opens that port in the browser |
| `chat(to)`, `say(session, text)`, `messages(session)` | Chat. Kept in memory only |
| `pair()` | Makes a code to pair with. To type a code, use `openCode` |
| `openTerminal(device)` | Opens the page of a terminal |
| `stop(session)`, `stopAll()`, `stopTerminals()` | Always possible, without a question |
| `retry(session)` | Sends the same files again to the same device |
| `dismiss(session)` | Takes something that is over off the list |
| `desktop()`, `setAutostart(on)` | Computers only: whether there is a tray, starting with the system, and whether Ctrl+Alt+K works, is taken, or cannot work |
| `watched()` | What a controlled computer showed last. New text comes as the event `watched` |
| `devices()`, `online()`, `look(device)` | The list, who is reachable now, and what this device may do there |
| `askPermissions`, `askUnattended`, `askHosting`, `askRemove`, `askClearHistory` | Open a question. They return `false` if nothing was changed |
| `deny(device, permission)`, `denyUnattended(device)`, `stopHosting()` | Taking something away needs no question |
| `thisDevice()`, `setName(name)`, `setTerminalLimits(idle, max)` | This device. Longer limits open a question |
| `services()` | Programs that run here and their ports, for "Share a port". Takes up to a second |
| `history()`, `checkNetwork()` | The lists for these screens. The check takes several seconds |
| `settings()`, `changeSettings({…})`, `chooseFolder()` | Settings. Another server or relay, or turning `direct_only` off, opens a question, and `false` means that nothing was changed. `relay` counts from the next start |
| `showSaved(session, index)` | Desktop: shows the file in its folder. Android: opens the list of downloads |
| `copy(text)` | Copies. Call it from a click |
| `shareCode(session)` | Android only: the share menu with the code |
| `pasteCode()` | Android only: the code that was copied. It throws if the clipboard holds anything else, which the page never sees |
| `isMetered()` | Whether the network costs money now. Always `false` on the desktop |

## States of a session

`session.state.is` is one of these. A session never goes back from an end state.

| State | Meaning | Show |
|---|---|---|
| `preparing` | Files are read once, or something is being opened | "Checking the file" |
| `code` | `state.code` can be used now | The code, "Waiting for the other device" |
| `calling` | Looking for a paired device | "Looking for …" |
| `asking` | A person on the other side has to say yes | "Waiting for approval" |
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
| Mobile data warning | `isMetered()` and `settings().warn_mobile_data`, before `send`. For receiving, the size is only known in the question: say it there with a change to `sheet.rs` |
| Enter a code, Wrong code, Nobody waiting, Checking the code | `openCode`, then the problems above and the state `calling` |
| Accept (all kinds), Name already exists, Accept a port, Remove device, compare words, permissions | Native dialogs from `Question.kt`. **B2 designs them.** Choosing between several files works |
| Trying a direct connection, Direct, Through a relay, Done | States and `progress`. Speed and time left: work them out from `progress` |
| Direct only: refused | Problem `no_direct_path`. "Use the relay once" does not exist: turn the setting off (this opens a question), and send again |
| Connection lost | State `lost`. The other device enters the code again. "Discard" is `stop` |
| Devices, No devices, One device | `Punch.devices`, `online()`, `look()` for what this phone may do there. "Words compared on" is `paired_at` |
| Pair: enter code | `openCode`, or `pair()` for "Show a code instead" |
| Needs approval | State `asking` while pairing. Nothing is stored before both sides said yes, so there is no half-paired device in the list |
| Terminal: Choose a computer | `devices()` and `look()`: computers whose `permissions` contain `terminal` |
| Unlock | The system asks, with the name of the computer. Comes by itself after `openTerminal` |
| Waiting for approval, Terminal, Stopped by the computer | `terminal.html`. **B2 adds the row of extra keys**: send them with `terminal.type` |
| Ports, Port open | `look()` for each reachable device, `usePort`, `openPort`. The amount of data is not measured |
| Share a port, Port shared | `sharePort`, `streams` is the number of connections |
| Chat, Chat: other side left | `chat`, `say`, `Punch.messages`; over means the other side left |
| History, No history | `history()`. Load it again when a session ends |
| Settings | `settings`, `changeSettings`, `setName`. The folder is always Downloads/Punch, so "Save files in" is only a text |
| Network check | `checkNetwork()` |
| Local network permission | **Not needed yet.** The app targets Android 16. From target 37 on, the permission `ACCESS_LOCAL_NETWORK` has to be asked for, or devices in the same Wi-Fi are not found |
| Notification | **Missing, B2.** See below |

**B2 still has to build:** the screens, a foreground service with a notification (without it, Android stops transfers soon after the app is left), a notification for questions that come while the app is not visible, and the design of the native dialogs.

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
| "Send with Punch" in the menu of files | Done on Windows, by the installer. `punch-app --send <files>` works everywhere |
| Quit while something runs | Done, in `desktop.rs` |
| Ctrl+Alt+K | Done. Registered only while somebody controls this computer, and tried once at the start. If another program has it, the main window, the settings and the sign say so, and Punch tries again until it is free. Not possible on Wayland, which they say too |

**Not built:** updates and signed installers. They need keys that only the owner can provide: [DESKTOP_RELEASE.md](DESKTOP_RELEASE.md).

While a mocked page is enough, `npm run screens` looks at every desktop screen in Chrome with a pretended Rust. `test/pair.ts` lets two real apps use every feature with each other (Windows, debug build).

## Android bridge

`Bridge.kt` can be called by Rust only. It has no permission entry, so Tauri refuses every page.

- **Files to send** are opened from their content address and handed to Rust as an open file. Anything that is not a normal file is copied to the cache first and removed at once.
- **Received files** arrive in the private folder of the app, then move to Downloads/Punch. While that happens they need twice the space. The system adds a number if the name exists; `session.saved` has the final name. If a file cannot be moved, for example because the phone is full, it stays in the private folder, the session says so, and the app tries again at its next start.
- **The key of the device** is encrypted with a key from Android Keystore, and in no backup. If Android loses that key, the app says so and does not make a new one quietly.
- **Unlocking** uses a second key that signs once for each finger, face or screen lock. A phone without a screen lock can pair, and the computer then says that nobody proved to be there.
- **No other app can cover a question** from Android 12 on. Before that, taps through another window are ignored.

## Limits that remain

- A script that got into the main page could send files that are already picked, share a port with a code, read and write open chats, and turn off the list of what the app did. None of that has a question of its own. Terminals that this computer gave are always listed. The content security policy is what has to stop such a script.
- On Android, questions need the app to be visible until B2 adds the notification.
- iOS is not prepared at all.

## Tests

| Command | Checks |
|---|---|
| `cargo test -p punch-app` in `core` | The app without windows, between two "devices" |
| `cargo test` in `apps/punch-app/src-tauri` | Every command is declared, checked and given to one page |
| `npm test`, `npm run check` in `apps/punch-app` | Names, sizes and types |
| `node test/drive.ts …` | The real app: what pages may do, receiving, declining, and on Android sending a shared file. CI runs it on Windows and in an Android emulator |

## Test on a real phone

**Not done yet: no phone was connected.** On the PC, with USB debugging on:

```powershell
cd apps/punch-app; npm ci; npm run tauri android build -- --debug --apk --target aarch64
```

```powershell
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

Use a `punch` built from the same commit on the PC (`cargo build --release -p punch-cli` in `core`).

1. **Receive:** on the PC, `punch send photo.jpg`. In the app, type the code, tap "Open code", then "Accept". The photo has to be in Downloads/Punch and open.
2. **Send:** in the Gallery, share a photo with Punch. Tap "Send". On the PC, `punch receive CODE`.
3. **Large file:** send 2 GB both ways with the screen on. Compare with `Get-FileHash`.
4. **Pair:** on the PC, `punch pair`. Type the code in the app and compare the words. The phone needs a screen lock.
5. **Terminal:** on the PC, allow it with `punch devices` and wait with `punch listen`. In the app, tap "Terminal". The phone has to ask for the finger and name the PC, and the PC has to say that the phone was unlocked.
6. **Remove** the phone on the PC while the terminal is open. It has to end within about a second.
7. Do 1 and 2 again with the phone on **mobile data**. Write down whether the app says "Direct".
