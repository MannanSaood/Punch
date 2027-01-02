# Security design: paired devices and terminal

**Status:** used without the owner's review. On 29 December 2026 the owner chose to go ahead with the recommended design and to test everything at the end. A reviewer without the author's context attacked it; see [Review](#review).

Nothing here is unbreakable. [What remains](#what-remains) lists what this design does not solve.

## What it has to do

1. Two devices pair once with a code. After that they find each other without one.
2. Each device decides what the other may do. Everything starts off.
3. Removing a device works at once, on this device alone, and ends its live sessions.
4. A desktop can let a paired device open a terminal. A phone can only be the one that asks.

## Who and what could attack

| | Threat | Main answer |
|---|---|---|
| T1 | Stolen or borrowed phone, unlocked | A terminal needs a fresh unlock on the phone, checked by the desktop, and approval on the desktop. Remove the phone from any other device. Files, ports and chat are **not** protected by the unlock |
| T2 | Someone sees or guesses the code | Verification words, and approval on both devices. A code works once and dies after 5 wrong tries |
| T3 | Someone in between while pairing | Same words: the attacker cannot choose keys that give matching words |
| T4 | Malicious or taken-over signalling server | Sees random names and addresses. Cannot read, alter or start a session. Can refuse service and see who is online when |
| T5 | Malicious relay, or someone on the network path | Carries encrypted QUIC. Sees temporary keys, never the permanent one. Can tell that it is Punch, and whether two devices are pairing or already paired |
| T6 | Paired device that was taken over | Has only what it was allowed. Every request is checked again in Rust. Remove it |
| T7 | Taken-over screen (the app's web view) | Approvals happen outside the main page: see [The apps](#the-apps). It can still misuse what is already open, such as a terminal on another computer, and give paired devices other names |
| T8 | Replayed, reordered or altered messages | Fresh keys for every session, counters, and signatures tied to one connection |
| T9 | Downgrade to an older, weaker protocol | There is one version. No negotiation |
| T10 | Flooding, or repeated requests until someone taps Approve | Limits, one question at a time, and a pause after each refusal |
| T11 | Another program run by the same user on this computer | **Not defended.** It can already do whatever the user can |
| T12 | Taken-over computer that a phone or another computer opens a terminal on | Its output is filtered: see [What the terminal shows](#what-the-terminal-shows) |
| T13 | Someone who persuades the user to approve | Warnings in plain words. A person can still be persuaded |

## Identity

Each device makes one Ed25519 key pair the first time it pairs. The private key never leaves the device, and is never logged, shown or sent.

**Sessions keep using a temporary network key, as they do today.** The permanent key signs each connection instead of being the network address. Two options were compared:

| | Permanent key is Iroh's key | Permanent key signs the connection (chosen) |
|---|---|---|
| Proof of identity | Comes with TLS | One extra signature each way |
| Relay and network see | The same key every time, so a device can be followed | A new key every session |
| App, CLI and several sessions at once | Clash: a relay keeps one connection for each key | No clash, except with a fixed port (`PUNCH_UDP_PORT`), which allows one session at a time |
| Change to existing code | Every way to open an endpoint | Small. Calls get their own way in, and then use the same steps as a code |
| Risk | Least new cryptography | A small signature step that has to be right |

The signature covers a value exported from the TLS connection (RFC 5705, `export_keying_material`). That value is different for every connection and known only to its two ends, so a signature is useless anywhere else.

```text
proof = Ed25519(identity, H("punch identity 1", role, host identity, guest identity,
                            export("punch identity")))
```

`role` is host or guest, so neither side can send the other's proof back to it. `H` is SHA-256 over all parts, each with its length in front. `export` gives 32 bytes. A device refuses its own public key.

### Where the key is kept

| System | Place | Protects against |
|---|---|---|
| Windows | Credential Manager, for this computer only (it must not roam) | Other users, copied folders and backups |
| macOS | Keychain | The same, and asks before another program reads it. App and CLI count as different programs, and so does every unsigned update, so macOS asks again |
| Linux desktop | Secret Service (GNOME Keyring, KWallet) | The same, once the keyring is locked |
| Linux without a desktop | File readable only by this user (`0600`) | Other users only |
| Android | File encrypted with a key in Android Keystore, left out of backups | Copied files. The app supplies this part |

- Punch says which one is used. It **never changes quietly** from the system's store to a file: if the store is unavailable, paired devices stop working with a message.
- The key can be read by programs of the same user (T11). A key that cannot be exported would be better, but the systems' stores do not offer Ed25519 everywhere.

## Pairing

1. One device shows a code, the other types it. This is the existing exchange (SPAKE2, 6 secret characters, once, 5 wrong tries).
2. They connect directly. Everything below runs inside that connection.
3. Commit, then reveal:

```text
host  -> guest   commitment = H("punch pairing commit 1", host nonce, host card)
guest -> host    guest nonce, guest card
host  -> guest   host nonce, host card
```

A *card* holds the permanent public key, the device's name and system, and, if there is one, the public unlock key. Nonces are 32 random bytes.

4. Both check the commitment and exchange identity proofs, so nobody can present someone else's key.
5. Both compute the words from everything above:

```text
words = first 44 bits of H("punch pairing words 1", export("punch words"),
                           host nonce, host card, guest nonce, guest card)
```

6. Both people compare **four words** (from the 2,048 words of BIP 39) and approve. Each device stores the other only after **both** approved.

**Why the commitment:** without it, someone in between could try billions of keys until the words match. With it, they get one try per pairing, with a chance of 1 in 2^44.

- The words are shown even though the code already protects the exchange. A code can be seen on a screen or in a message. The words are what then stops a stranger.
- **They do not help if you pair with the attacker on purpose.** The screen says so, and asks "Did you start this?"
- If only one side stores the other because the connection broke at the last moment, nothing opens: the other side does not know it. The app says so and suggests pairing again.
- Pairing again with the same device replaces the old entry and **turns every permission off**.
- The name is fixed at pairing and unique in this device's list: a second "Pixel" becomes "Pixel 2". The other device cannot rename itself later. The person here can, which changes nothing else: names stay unique, permissions and the key belong to the same entry, and "More about this device" still says what it called itself. Nobody is asked, so a taken-over page could swap the names of two devices. What they may do does not move with the names.
- Approval waits at most 5 minutes.

### What both keep

From the pairing connection both derive the same 32-byte **link key**: `H("punch link 1", export("punch link"), host identity, guest identity)`. It is used only to find each other. Knowing it is not enough to connect, because every session also needs the proof of identity.

## Finding a paired device

| | Punch's own server (chosen) | Iroh's address lookup |
|---|---|---|
| What gets published | Nothing. The server introduces two devices that are online together | A signed record of the device's addresses, for everyone who knows its key |
| Who learns what | The server: IP addresses, a random name, times | DNS servers and anyone with the key: when and where the device is online |
| Own server possible | Yes, already | Yes, one more service |
| Needs a permanent network key | No | Yes, see [Identity](#identity) |
| Works if Punch's server is down | No | Yes |

Lookup stays off and is not offered in v1.

How it works:

- A device that wants to be reachable tells the server one random-looking 256-bit name for each paired device: `HKDF(link key, "box" || its own public key)`. The other device can compute it. Nobody else can guess it.
- To call, a device joins that name. Both prove that they know the link key, with the same exchange as for a code and a 256-bit secret from the same key. Only then do they send addresses, encrypted.
- Then they connect directly. The called device proves its identity first, then the caller proves its own and says what it wants. So nobody learns what a device wants by answering in place of another.
- **A device is reachable only while the app is open or `punch listen` runs.** Never by default.

- One caller at a time is let in. It has 15 seconds to connect and prove itself. The session itself no longer needs the server.
- If app and CLI both listen, or an old connection lingers, the newest one gets the calls.

**The server can follow a device.** The names stay the same as long as the pairing exists, so it can see that a name moves from one IP address to another, when it is online, and which names belong to one device. Changing them daily was considered: a device has to list the names of neighbouring days on the same connection, which gives the link away again. Running your own server avoids this.

It can also refuse service. It cannot: learn public keys, names of devices, what a session is for, or anything in it.

## Permissions

| Permission | Allows the other device to | Asked each time |
|---|---|---|
| Files | Offer files | Yes, with name, size and risk |
| Clipboard | Send text or a link for the clipboard of this device. It can never read it | Yes, with the size and the number of lines, or with the whole link |
| Find | Make this phone ring, and see how full its battery is | **No.** Nobody may be near it |
| Notifications | Show its notifications on this computer | No |
| TVs | Look for TVs in the network of this device, and show its screen on them | **No** |
| This screen | Ask to see and use the screen of this phone | Yes, always, and Android asks as well |
| Ports | Open ports that this device is sharing **with it** right now | No. Choosing the port and the device is the approval |
| Chat | Start a chat | Yes |
| Media | Play, pause, go to the next piece and change the volume of this computer | **No** |
| Terminal | Ask for a terminal | Yes, unless [unattended](#without-a-person) |
| Control | Ask for the pointer and the keyboard of this computer | Yes, always |

- All are **off** after pairing. Permission on one side gives nothing on the other.
- Checked in Rust, on this device, from the stored list: when a session starts, when somebody says yes, for every new port connection, and once a second while anything runs. The first two read the list from the disk again.
- Every pairing and every permission that is turned on gets a new random number. A session remembers its numbers and ends when they no longer match. Turning something off and on again therefore ends what was running.
- A device can ask what it may do here. It learns its own permissions, the ports shared with it, and nothing else.
- A refusal does not say why in detail: "not allowed".

### The list

`devices.punch` in the Punch folder, encrypted and authenticated with a key derived from the permanent key (ChaCha20-Poly1305, new random nonce for every write).

- **Changed, damaged or unreadable:** no paired device can connect, and Punch says so. It never starts a new empty list by itself. `punch devices reset` does, after a question. It also makes a new permanent key, so no old list fits any more.
- **An old copy put back**, for example from a backup, would bring back removed devices. So a counter goes up with every change and is also kept beside the key. An older list is refused. This is against accidents: a program of the same user can change both.
- **Order:** under the lock, first the list, then the counter, and only then "removed" is reported. A program that starts reads the counter first, accepts a list that is the same or newer, and corrects a counter that is behind. While running it looks only at the list and never accepts one older than it has seen. A missing counter is an error.
- Written to a new file, then swapped, under a lock that app and CLI share.

### Removing a device

- Local and immediate. No network needed. The other device is not asked.
- Order: first the device is refused in memory and its sessions are ended. Then the list is written. Whoever holds a terminal could fill the disk or block the list, and must not be able to stop this way. If writing fails, Punch says so loudly and keeps refusing the device as long as it runs.
- Another Punch program (removing with the CLI while the app hosts) lets no new session start from that moment, and ends what is already running within about a second. If it cannot read a valid list for 3 seconds, it ends every session with paired devices.
- For a terminal, all programs started in it are ended as well, as far as the system allows.
- The device's name on the server disappears at the same time.
- Coming back needs a new code, new words and new approval.
- **Removing does not undo what happened before.** Someone who had a terminal may have changed anything the account can change.

## Terminal

A terminal is full control over the user's account. Everything else in this section makes it harder to open one by accident or in secret. **Nothing limits what someone does once it is open.**

Conditions, all needed, all checked by the host in Rust:

1. Built for a desktop system. Android and iOS builds **do not contain** the hosting code.
2. The switch "Paired devices may ask for a terminal here" is on. Off by default.
3. The device has the Terminal permission.
4. Punch does not run as root, with single rights of root (Linux capabilities), with an elevated token, or as a Windows service. There is no override. A systemd service under an ordinary account is allowed: that is how a server without a person is run.
5. No other terminal is hosted on this computer, by any Punch program of this user.
6. The other device proved that a person is there, if it has an unlock key.
7. Someone at this computer approved **this** session, or unattended access is on for this device and has not expired.

The place for the one session is taken before anyone is asked. After the answer, **all conditions are checked again**, right before the shell starts. While it runs, the switch, the permission and the end of unattended access are checked every second.

### A person at the other device

A phone makes a second key pair, P-256, in its hardware. Using it needs a fingerprint, face or the screen lock **every time**. Its public half is part of the card, so the words cover it.

The host sends 32 random bytes. The phone signs them together with the exported value of this connection:

```text
"punch unlock 1" || export(32 bytes, "punch unlock") || challenge
```

- If a device paired with an unlock key, the signature is **required**. Leaving it out ends the request.
- Adding or changing an unlock key later means pairing again.
- A computer without such a key can still ask. The approval then says "Not confirmed by an unlock".
- The host cannot verify that the key really is in hardware. A taken-over phone could have registered any key while pairing.

### Approval

The request names the device, says how it was confirmed and when the session ends, and warns: full control, did you start this? Yes never has the focus. No answer in 2 minutes means no. After a refusal the same device has to wait 30 seconds before it may ask for the same thing again, and 10 minutes after three refusals in a row. This counts for files and chats too.

The other device chooses the moment of a question, so an answer to something else must not fit. In a terminal, `punch listen` asks for a random number that is shown in the question, drops what was typed before it, and does not take an answer in the first second. On Windows a line that was half typed may survive, so a `yes` that somebody was typing for something else could still answer a question about a file or a chat, but never about a terminal. The app uses a window of its own whose buttons do not work at once.

### Without a person

For a server that nobody sits at. Separate from the permission, for one device, and it **always expires**:

- up to 30 days if the device has an unlock key, which is still needed for every session;
- up to 24 hours if it has none, after an extra warning.

Turning off the permission or removing the device ends it too.

### The session

- A real terminal: a PTY on Linux and macOS, ConPTY on Windows. The user's own shell, in the home folder. **The other device cannot choose the program, its arguments, the folder or the environment**, only the window size.
- Variables starting with `PUNCH_` are removed from its environment.
- Ends after 10 minutes without input and after 60 minutes in total. The host can change both, up to 8 hours.
- One session at a time.
- The shell starts only after the other device has opened the stream for it, within 10 seconds of the approval. An approval cannot be saved for later.
- While it runs, the host shows who is connected and for how long, and can stop it: in the app, with a shortcut, with `punch stop`, or with Ctrl+C in `punch listen`.
- Ending it ends the programs in it. Programs that deliberately detach **survive**, as they do with SSH: `setsid` or `systemd-run` on Linux and macOS, scheduled tasks, services and WMI on Windows. A job object covers the rest there.
- The log keeps who, when, how long, how it was approved and how it ended. Never what was typed or shown. The start is written before the shell starts, and without it there is no session. Whoever has the terminal can change the log.

### What the terminal shows

The computer that is controlled may be the attacker. What it sends is not just text: terminals obey codes in it. Before the controlling side sees it, Punch removes codes that read or write the clipboard, move or measure the window, make the terminal answer with its title, show notifications, or are unknown long commands. Of the modes that a program can switch on, only a known list gets through, and all of them are switched off again at the end. Colours, cursor movement and window titles stay. The amount waiting to be shown is limited. Errors never repeat text that the other device or the server wrote. Links still need a tap, and the app shows the address first.

### Limiting the shell

A list of forbidden commands was rejected: any shell, script or editor gets around it, and it would look like protection.

| Way to confine it | Result |
|---|---|
| Linux: Bubblewrap, Landlock | Works, but hides the files and programs people want a terminal for. Needs rules for each user |
| macOS: `sandbox-exec` | Marked as deprecated by Apple |
| Windows: AppContainer | Ordinary shells and tools do not work properly in it |
| A separate account for Punch | Works everywhere and is enforced by the system. **Recommended for servers**, and set up by the user |

v1 does not confine the shell and does not claim to.

- **`sudo` without a password** makes the terminal a root terminal. Punch cannot reliably detect that and says so in the documentation.
- **On Windows, an account that is an administrator can become Administrator without anyone at the screen noticing.** Microsoft does not treat the elevation question (UAC) as a security boundary, and ways around it are known. Punch detects such accounts and warns when terminals are allowed and at every approval.

## Input from the other side

- Every message has a length limit that is checked before memory is reserved, and a time limit.
- Unknown versions, kinds and fields end the connection. Numbers are checked before they are used.
- Names of devices: 1 to 40 visible characters. Control characters and characters that change the direction of text are refused.
- File names keep their rules, and characters that change direction are now refused as well.
- **Folders:** see [below](#whole-folders).
- Chat and names are text, never markup. The app sets them as text.
- The parsers are fuzzed.

### Files

- **Every file is checked with SHA-512**, in parts of 1 to 64 MB. Nothing was left out to make Punch faster: both sides only do it while they read, send and receive anyway.
- The sender reads all of a file before there is a code or an offer, so its checksum is fixed when the other person says yes. If the file changes after that, the transfer ends with an error.
- The receiver hashes each part while it arrives, reads it back from the disk, and compares it with what the sender says. Once all are there, it checks the checksum of the whole file, puts the file in its place, and reads all of it once more. Only then does it count as delivered.
- Encryption already keeps others from changing anything on the way. These checks find mistakes in Punch, in memory and on disks.
- **A file that the system still has in memory may be read from there** and not from the disk itself. So a disk that loses data later is not noticed.

### Whole folders

- An offer says the name, the size, the number of files and folders, the three riskiest files, and the hash of the full list. The list itself comes after the person said yes, because it can be 8 MB. It has to have that hash.
- **The whole list is checked before anything is created.** One bad path refuses all of it. Each part of a path follows the rules for file names, on every system: no `..`, no drive, no `/` or `\` inside, no reserved Windows names (also not `NUL .txt`), no `:`, no characters that change direction, none of Punch's own endings. Folders with a Windows class in their name (`x.{…}`) are refused.
- At most 10 folders in an offer, 10,000 files and 10,000 folders in a folder, 32 levels, and 512 bytes for a path.
- Two paths that differ only in upper and lower case, or a file and a folder of the same name, refuse the folder. File systems have more rules of their own about what is the same. So files are only ever created, never replaced, and files and folders are counted at the end. If two became one, the folder does not arrive.
- **The risk is that of the riskiest part.** The receiver works it out itself. It also works out the three riskiest files from the list, and the person has to have been told three that are as risky. So an offer cannot name one program and two harmless files, and hide 500 other programs. With another number of files or folders, or another size, nothing is saved either. `.app` and similar folders, which a Mac starts like a program, and folders such as `.git` or `.vscode`, whose settings start programs, count as high risk, also a file with such a name, and also with invisible or old letters that a Mac reads as the usual ones.
- It grows in a work folder next to its place, whose name depends on the content, and for a paired device also on the sender. Only what Punch itself left there is cleaned up. A link in the place of that folder, or of one inside it, is refused. Only a complete folder gets its name, and it never replaces or joins a file or folder that exists.
- **Sending never follows links**, which could lead out of the folder. They are left out, counted, and the person sees the number before sending. A folder that the person chose may itself be a link.
- **Nothing is sent that was written after the offer.** Before every request and after every block that is read, Punch looks whether the file is still the same one, with the same size and time of change. If not, it reads all of it again, and the transfer ends unless its hash is still the offered one. This also holds for single files.
- **On Android**, a folder is copied from the private folder of the app to `Downloads/Punch` under another name first, and gets its own only when it is complete. For a folder to send, the list comes from the app that keeps it, so its paths are checked like those from another device. Files that are no real ones stay out and are counted, and a folder that is still loading is refused. The app keeps the permission to read the folder until it starts the next time, so that sending goes on without a window. Android itself does not let anybody choose all of Downloads or of the storage.
- Permissions and times are not sent, so nothing arrives as executable.

### Files without a question

- Off at first, for each device. A person turns it on in a question that Rust opens, and off with one click. Taking away the permission for files, or removing the device, ends it as well. If that happens while such files arrive, they stop.
- **A list of what may come, not of what may not:** pictures, sound, video and plain text, by their ending. A type that nobody thought of still asks, and so do documents, web pages, archives, playlists and files without an ending. So do hidden files, names with characters that change the direction or cannot be seen, and text files that tools for programmers obey, such as `CMakeLists.txt`. Punch goes by the name and does not look inside.
- One other file in an offer is enough for a question about all of it. **In a folder every file counts**, and every name of a folder. The offer names the files that need a question first. The whole list is checked before anything is created, so an offer that lies about it saves nothing.
- At most 1 GB and 500 files and folders a day for each device. After that Punch asks again. The amount is counted from the offer and kept in memory, so it starts again with the app.
- Such files do not count as a yes of a person: after refusals, the pause before the next question stays as long as it was.
- On a phone, Punch asks while the network costs money. It looks again every few seconds: if a phone leaves the Wi-Fi meanwhile, what nobody was asked about stops.
- On a phone, a silent notification says what came and from whom, also if only a part of it came, or if it could only be saved after Punch was closed and opened. New files are added to it until somebody dismisses it. A locked phone shows no names. Android ends apps more often than a computer does, so the limit for a day also starts again more often there.
- They go into the usual folder, never replace anything and are never opened by Punch. Home says that nobody was asked, also if only some of them came. So do the history, which keeps them even if it is turned off, and the log of transfers.
- `punch listen` still asks about every file.

### Clipboard

- **Only a person sends it**, unless the clipboard is [shared](#a-shared-clipboard): with a button, or with a shortcut that is off at first and goes to the one device that was chosen for it, in a question that Rust opens. Removing that device turns it off. If it was removed with the command, the next press does. Without a shared clipboard, nothing watches it, and nothing is sent when it changes. The button only works while a window of Punch is in front, and Rust reads the clipboard itself, so the main page never sees the text.
- A device can never ask for the clipboard of another one. There is no message for that.
- **Only text, up to 512 KB.** Android does not take much more at once. Pictures, files and formatted text are not sent. Control characters are removed before sending, and text that contains some is refused on arrival, because a terminal could take them as commands.
- **The receiver is asked each time** for text that a person sent. The question says how many bytes and lines it is, before the text is sent, and warns that a terminal can run each line. If the text has characters that nobody can see, it says so. It does not show the text, because that could be a password and others may see the screen. What arrives has to be exactly what was announced. Nothing gets onto the clipboard after somebody stopped it.
- **Never kept or logged.** The history says that text was sent, to whom and when. Punch wipes its own copies afterwards. Those of the libraries for the network and the clipboard are not wiped, and on Linux Punch holds the text for as long as it is on the clipboard.
- What arrives is marked so that the clipboard history of Windows, its shared clipboard, and programs on macOS and Linux that respect such a mark do not keep it.
- **On Android**, the system only lets the app in front read the clipboard, and says on the screen that Punch did (Android 12 and later). Only text is taken: Punch never opens an address that another app copied. What arrives is marked as sensitive, so Android does not show it on the screen, and keyboards should not keep it.
- `punch listen` has no clipboard. It shows the text after a yes, where it stays until the window is cleared.
- One at a time for each device, so a key that is held down sends once.

### Links

- Text that is nothing but the address of a web page is sent as a link. **The question shows the name of the server and the whole address**, and opening it is a tick in that question, which is off at first. A page never opens before a yes, and the clipboard gets exactly the address that was shown.
- Only `http` and `https`, up to 2048 characters, and only addresses that cannot look like another one: no letters of other alphabets, no spaces or hidden characters, and nothing in front of the server, as in `https://bank.example@evil.example`. Anything else is normal text, which cannot be opened. Both devices check this.
- The address is in the offer, so the other device gets it even if the person there says no. With a shared clipboard it is not, because nobody is asked there.
- Punch cannot know whether a page is harmful.
- **On Android, other apps can share text or a link with Punch.** It waits in Rust until somebody chooses a paired device. The page learns the number of lines, and the address if it is a link. If another app shares a file with a few words, only the file is taken.

### Finding a phone

- **A permission of its own, off at first, and only on phones.** The phone is not asked each time, and the question for the permission says so.
- It rings like an alarm for half a minute, as loud as the phone can, and then alarms are as loud as before. A device can do that three times a minute. It ends with a button, by swiping the notification away, or by opening or closing Punch. After that, nobody can make it ring for five minutes.
- The notification names the device. A locked phone shows no name.
- How full the battery is, and whether it is charging, is only told to devices with this permission, and only when they ask what they may do.

### Media keys

- **A permission of its own, off at first, and only for computers.** Nobody is asked each time, and the question for the permission says so.
- Only the keys for play or pause, next, previous, louder, quieter and mute. With this permission alone, the computer refuses every other action and ends the session, whatever the page of the other device sends.
- It is not listed while it runs, and not in the history. Taking the permission away ends it within a second.

### Pointer and keyboard

**Whoever has them has the account, just like with a terminal.** They can open a terminal themselves. So what protects a [terminal](#terminal) protects them too:

- A permission of its own, off at first, with the same warnings. A person at the computer says yes **each time**. There is no access without a person for this.
- If the other device can prove that a person is there, it has to do that each time.
- Not while Punch runs as root, as Administrator or as a service.
- Only one device at a time has the pointer. Another one may have a terminal meanwhile. It ends after the same times as a terminal: 10 minutes without use, 60 minutes in total, unless the owner changed that.
- The sign that stays on top, the bar in the window, the tray, the shortcut, `punch stop` and every Stop button end it. So do taking the permission away and removing the device. After that, nothing that was still on its way is done, and a button that was held is let go.
- The log keeps who, when, how long and how it ended. Never what was typed or clicked.
- The switch "Paired devices may ask for a terminal here" does not count for it.

What is different:

- **The other device cannot answer the questions of the app.** While one is open on this computer, everything from the other device is dropped, and its person is told why. So it cannot click on "Allow" there. This is checked before every single action.
- **That does not keep it from giving itself more.** It can press "yes" in every other program, and in dialogs of the system such as the one for the download folder. It can use the main window of Punch like a person. **Where the `punch` command is installed, it can open a terminal on the screen and use that to allow itself a terminal without questions, which lasts longer than this session.** Look at the permissions afterwards if you do not trust whoever had it.
- **Windows keeps it out of windows of programs that run as Administrator,** and out of the question for administrator rights if that has a screen of its own, which is usual. Nothing like that was checked on macOS and Linux.
- **The other device does not see the screen.** Punch sends no picture.
- **Not on Wayland:** it lets no program do that. The app does not offer the two permissions there. On macOS, the system asks for "Accessibility" first, and a person has to turn it on in the settings. Once it is on, every part of Punch could use it.
- On the phone it has **a page of its own** with a ticket, like a terminal, and for the same reason. The main page can only press media keys.
- The command line turns both away.

### A shared clipboard

Text that somebody copies on one device can then be pasted on the other. **This went ahead without the owner looking at this design**: they asked for the feature and for the work to continue without them. It changes the rule that only a person sends the clipboard, so it is the first thing to look at.

- **Off at first, for each device, and only on if a person on each side said so.** Neither side sends or takes anything without its own permission. The question is opened by Rust and says what it means. One switch on a device does two things there: what is copied goes to the other one, and text from the other one replaces what is on the clipboard without a question. If only one side wants it, the other one refuses, and nobody is asked.
- It ends with one click, at once and both ways, also if `punch devices` or another program does it while text is on its way. Taking away the permission for text, or removing the device, ends it as well. The question also allows the device to send text at all, and that stays allowed when sharing is turned off.
- **What is marked as secret stays.** Password managers do that, and so does Punch with everything that came from another device, so text does not go on to a third device or back. On Windows these are the marks that keep text out of the clipboard history and the shared clipboard of Windows, and on macOS those of nspasteboard.org. A mark that is there counts, whatever its value is. **Without a mark, Punch cannot know that something is a password**, and sends it.
- Punch waits until the clipboard has been the same for a moment, and looks at the marks before and after reading. What was copied before it was turned on is not sent.
- **Linux only receives.** The library that Punch uses for the clipboard does not say what is marked there, so what is copied on Linux does not go anywhere by itself.
- **A phone gives only what was copied in the last two minutes, when Punch comes to the front.** Android lets no app in the background read the clipboard. Punch looks at the mark and the time first, which does not count as reading.
- The same limits as for other text: 512 KB, no control characters, nothing in the log or the history. At most 10 texts a minute are taken from a device, and 8 go out to all devices together, because the server takes only 20 connections a minute from one address. If more is copied, only the latest counts, and it can come up to a minute late. Whoever cannot be reached within 20 seconds does not get it later.
- Such text does not count as a yes of a person, and cannot lead to a question. It does not wait for open questions or refusals, and does not keep the device from asking something else. `punch listen` refuses it.

### Notifications of a phone

- **Only from a phone to a computer, and off at first on both.** On the phone, a question names the computer and says that messages and codes can be among them. On the computer, it is a permission. Android has a third switch, which only a person can turn on in its settings.
- Nobody is asked each time, so what arrives is only text in a notification of the system. A click on it does nothing in Punch. It is one line for the title and one for the text, without hidden characters or ones that change the direction, and never markup, also where a Linux desktop would read it as such.
- **The name of the phone comes first**, as it is on the computer. So none can pass for one of another program or device.
- **What goes:** what makes a sound or stands out on the phone at that moment. **What does not:** what an app or the person keeps off the locked screen completely, or only on that device, what goes on all the time, progress, music, work profiles and other users, silent ones and silent changes, those of apps that are paused or held back by "Do not disturb", and those of Punch. **What a locked phone shows without its text does go, with the text.** Most messages are of that kind, and the question says so.
- Android only tells Punch about notifications while a computer gets them. Punch lets go of that by itself when the last one is turned off.
- At most 20 in a call and 10 calls a minute, also in `punch listen`. In the app, more than three at once become two and a number.
- Punch neither keeps, lists nor logs them, on both sides. A computer that cannot be reached does not get them later, and none is sent that waited for more than 30 seconds. A computer that shows none at all only says so in its log. The system of the computer may keep them in its list.
- It ends with one click on either side, at once, and when the device is removed.
- Only the [full version](APP_CONTRACT.md#two-versions-for-phones) of the Android app can read notifications. The basic one does not have that code.

### The screen on a TV

The screen goes straight to a TV with Google Cast in the same network, without any paired device. For a TV in another network, see [below](#a-tv-in-another-network). **Both went ahead without the owner looking at this design.**

- **A person chooses each time.** The web view asks what to show, and no page can answer that. Nothing goes to the TV before. Nobody can start it from another device. It ends with the window, a button, the TV, or when the TV says nothing for 15 seconds.
- **A page of its own** (`tv.html`) has the commands for it, and nothing else of Punch. The main page can only open it.
- **Anybody in the network can say that they are a TV, and call it "Living room".** So Punch checks what Chrome checks: the TV has to sign the certificate of this very connection with a key for which Google vouches. Whoever passes the answer of a real TV on has another certificate. If the check fails, a question says what that means, and Rust refuses to show anything without a yes. Old devices that only sign with SHA-1 count as not checked.
- Punch does not fetch the list of keys that Google has called back. A key that was stolen from a real TV would pass.
- **Pictures and sound are encrypted** with AES-128 and keys that are new each time, and go to the TV through the checked connection. That is what Google Cast prescribes. **It does not notice if somebody in the network changes them on the way**, and they see how much is sent and when.
- Only addresses of private networks are asked and used. What a TV sends is read in Rust without `unsafe`, with fixed limits.
- The page gets the name and the model of the TV as text without hidden characters, and never its address.

#### A phone on a TV

A phone does the same without a window of its own, because people leave Punch to show something else. It went ahead without the owner looking at this design.

- **Two questions, each time.** First one of Punch, which names the TV, says that everybody there also sees messages and codes, and warns if the TV could not prove that it is one. Then the one of Android. The TV starts nothing before the second yes. The page can only ask for it, and no other device can.
- **The name of the TV is what the TV says**, so it is never shown like that of a paired device.
- It is the whole screen, with what media and games play, as for [a computer](#the-screen-of-a-phone): never the microphone or calls, and apps can hide from it. It cannot go to a TV and a computer at the same time.
- **It ends** with "Stop" in Punch, in its notification or in the status bar of Android, when the phone is locked, at the TV, when the TV says nothing any more, when Punch is thrown away, and after two hours at the latest.

#### A TV in another network

A paired device near that TV, the *helper*, looks for it and passes everything on. It needs the permission "TVs", which is off at first.

- **The helper sees nothing.** The caller makes the same encrypted connection with the TV as if it were near, checks the same certificate, and agrees on the keys inside of it. The helper passes on bytes that it cannot read. It sees which TV it is, how much goes there, and when. A helper that pretends to be a TV fails the check, and the question of above says so.
- **The caller cannot reach anything else there.** It names a TV from the list that the helper found itself, never an address. The helper connects to the port of Google Cast of that TV, and passes packets to one other port of the same TV from 1024 on. Nothing else in that network can be reached that way.
- **But it can do everything with that TV that Google Cast allows**, and not only show its screen: also at night, loudly, and with what nobody wants to see there. Nobody is asked, because there may be nobody near the helper. So give it only to devices that are yours, or of people whom you would give the remote control.
- It also learns the names and models of all TVs with Google Cast in that network.
- **Only over a direct connection**, never through a relay. Whoever sees the traffic between the two networks sees that much is sent, and nothing of it.
- It ends as soon as the permission is turned off or the device is removed on either side, when the connection breaks, and a minute after nobody uses it. A device that helps one caller can be called by others at the same time, within the limits for all calls.
- **The pictures do not slow down for others like a file does.** They have a limit of their own, at most 8 Mbit/s, which goes down when they arrive late or get lost. What the TV and the helper send back stays within a small limit, whatever it is.

#### Punch on a TV

The Android app is also the one for Android TV. On a TV it is such a helper for itself.

- **It only offers itself.** Other TVs in the same network are not in its list, whatever answers there, so "may show its screen here" means this TV.
- **The only permission there is for the screen.** Files, text, chat, ports and everything else cannot be turned on.
- Pairing, that permission and staying reachable are questions of the system, as on a phone. The remote control starts at the title of a question, and comes to the safe answer before the other one.
- **Whoever holds the remote control can answer them.** A TV has no lock. So everybody in that room can pair a device, and then show something there. They cannot reach anything on your computer that way.
- On Android 11, another app on the TV can cover a part of a question, for example the warning. On a phone, a touch then does not count. There is no such protection for a remote control. From Android 12 on, no other app can cover it.

### The screen of a phone

A paired computer sees the screen of an Android phone and uses it with its mouse and keyboard. **This is as powerful as holding the unlocked phone**: it sees messages, codes for signing in and what is typed, and can open and change what the person could. It went ahead without the owner looking at this design.

- **Two questions, each time.** The permission "This screen" is off at first and only lets a device ask. Then Punch asks who it is for and says what it means, and after that Android asks in its own dialog. Neither can be left out, also not while the phone stays reachable, and no answer means no.
- **What apps play is heard as well**, if the person allows that: music, videos and games. Android calls this recording audio, and asks for that permission once. After a no, the phone is shown without sound. **Never the microphone, and never calls**: Punch takes the sound only from the recording that Android just allowed, and apps can forbid it. The permission itself would also cover the microphone, and it stays until somebody takes it away. So it has to be trusted that Punch does not use it, and no page can ask for it: every request of a page for the microphone is refused. The phone goes on playing the sound too.
- **Seeing and touching are apart.** Android lets Punch touch the screen only after a person turned that on once under Accessibility. Without it, the computer can only look. Punch asks Android for gestures and for writing in a field, and **not** for the contents of the screen or the events of other apps. Android still warns that such a service could do more, and everybody who installs Punch has to trust it with that.
- **Only the full version of the app shows the screen to a computer.** The [basic one](APP_CONTRACT.md#two-versions-for-phones), which most people get, turns every such call away. It does not have the code that touches, and neither does it have the one for notifications.
- **That switch stays on** until somebody turns it off. Punch touches nothing without a session that a person allowed, and nothing once the screen is not shown any more, even if the other device goes on sending.
- **Nobody far away can answer Punch.** While Punch asks anything, touches and keys are thrown away and a finger that is down is lifted. The same does not hold for other apps and for Android: a question of theirs can be answered from the computer, for example one for a permission or a payment without a fingerprint.
- Apps can hide from it. Banks often do, and then that part is black, for Android as for Punch. Android 15 hides one-time codes in notifications while the screen is shown.
- **It ends** when the phone is locked, with "Stop" on the phone, its notification or the sign of Android in the status bar, when the window is closed, when the permission or the device is removed on either side, when the connection breaks, after 30 minutes without use, and after two hours.
- **Only over a direct connection**, never through a relay, encrypted like everything else. The phone sees to that itself, whatever the computer says. Nothing is recorded on either side, and nothing of it is in a log.
- **The window on the computer** has only the commands for that one phone. The main page can open it, and cannot use the phone. The pictures come from the phone, so a phone that somebody took over could send pictures that are made to break the decoder of the web view. That decoder is the one that plays videos of every web page.
- **Before it was merged, an AI reviewer who only read the code** found nine defects, and all are fixed. The worst: a manipulated computer that took no pictures could go on touching the phone after it was locked. And only the computer saw to it that no relay was used, here and for a TV in another network. Nobody from outside has reviewed it.
- What the computer sends is read with fixed limits: places on the screen, ten keys, and text of a limited length without control characters.

### One code for several people

Somebody collects files from several people, or gives the same files to several people, with one code. None of them has to be paired. It went ahead without the owner looking at this design.

- **The code only brings people here. It lets nobody in.** Everybody gets a question of their own on the device with the code, one after the other. Without a yes, no file is sent in either direction. Whoever waits for files does not even learn what there is: not the names, not how many, not the size. Whoever wants to send some tells their names, sizes and checksums with the question. And before any question, both devices learn each other's addresses, as with every code.
- **The code is made and checked like every other one**, so each person proves that they know it and the server never sees it. What is different: it works more than once. It ends after 10 minutes, after 5 wrong tries in total, or with "Close the code". At most 16 people are there at the same time. Who was there when it ended can finish. If the last one was just on the way, the screen can take up to half a minute to show that the code ended, but nobody new gets in.
- **Names prove nothing.** People type them, and anyone with the code can type any name, also the one of a paired device. So the question puts the name in quotation marks, which a name cannot contain, and says that this is not a paired device.
- **Words to compare.** Both sides show the same four words for each person, made like those of [pairing](#pairing): the device with the code commits to a random number before it sees that of the other one, and the words belong to this one encrypted connection. Somebody in between, who knows the code, cannot make them match, apart from luck. **This only helps if people compare them**, and nobody has to. No permanent key is shown to the other side.
- **Everybody has a connection of their own**, encrypted from end to end. Nobody learns who else is there, or sees the files of others. One that breaks off or declines does not disturb the rest.
- **Little can be done to this device before the yes.** Until then, it keeps at most 256 KB of what somebody sends, writes nothing about them into the history, and [guesses no ports](#finding-a-paired-device) for them, because that sends thousands of packets to an address that they name. After a yes, it does that for one person after the other. With "direct only", guessing has to come first, and happens at most three times for a code.
- **People who come at the same moment wait for each other**, up to 16 of them on the server. Each has 8 seconds for every answer there, which takes no person. So somebody who says nothing holds up the others, but only for a while.
- **Each person gets a new folder** when files are collected, named after them: "Ann", then "Ann (2)". What a name could do to a path is taken out first, and a name that is not safe on every system becomes "Guest". Nothing is ever overwritten. Files that arrive only in part are taken away again, unless Punch itself is ended meanwhile.
- **The same checks as for any file**: names, risk, size and checksum. The question lists the files, risky ones first, with the same warnings, and each can be left out. Which ones were taken is in the log of transfers.
- **Before it was merged, an AI reviewer who only read the code** found nine defects. It found no way to get files without a yes, or to write outside the folder of a person. The worst were that people who came at the same moment broke off each other, and that somebody who had not been let in could make this device send thousands of packets to any address. Eight are fixed. The ninth is the half minute above, which was shortened from two. Nobody from outside has reviewed it.

## The apps

- **Desktop:** questions that give access appear in a separate window with its own small page. Only that window may answer them. Tauri lets every window call every command unless told otherwise, so all commands are declared in the build (`AppManifest::commands`), given to windows one by one, and Rust checks the name of the calling window again. The main page cannot open windows.
- **Android:** there is one web view, so these questions use native dialogs: pairing, permissions, files, ports and removal. The unlock question names the computer.
- **An open terminal is a page of its own** that shows nothing from other devices except the terminal. Script in the main page would otherwise be able to type into it.
- The pages load nothing from the network, have a strict content security policy, and show names, chat and file names as text, never as markup.
- No page gets the permanent key or the link keys.
- **Each terminal page gets a random ticket in its address**, and every key press has to carry it.
- **On Android, all pages share one web view**, and a script can change its address without loading anything. So Rust does not go by the address. It notes which page it saw being loaded, gives that page a new secret, and refuses every command without the current one. Page and secret are checked together at the moment that a command arrives, so a page that is gone cannot use what the next one may do.
- **Questions need a moment.** The button for yes only works after the question has been in front for 0.7 seconds, and that time starts again whenever something else was in front of it. So a click meant for something else approves nothing.
- **Typing approves nothing.** The button for yes never has the focus when a question opens.
- **The warning comes first**, right after who asks, and risky files are listed before the others. A long list cannot push them off the screen.
- On Android 12 and later, other apps cannot cover a question. Before that, no tap counts while another app covers any part of it.
- **A QR code only saves typing.** It holds `PUNCH:` and the code: no server, relay, link or name. Whatever a camera finds goes to Rust, which refuses everything else, so a page never sees other text. After that, every question and the comparison of the words are the same as for a typed code.
- **The camera is outside the page (Android).** Pictures are read in memory on the phone, one at a time, and none is kept or sent. The app asks for the camera when somebody taps "Scan", after saying why. Once the app may use it, the web view could pass that on to a script, so every request of a page for the camera, the microphone or the location is refused, and so is every field of a page for a file, a photo or a video. Scanning never opens in front of a question. Punch registers no link of its own, so no other app or web page can hand it a code.
- **Staying reachable is a decision of its own (Android).** It is off until a person agrees to a native question that names the cost. It changes only when the phone can be called, never who may call or what they may do: the list of devices, their permissions and every question stay. Without a window, a question is a notification that can only open the app, and no answer means no. Neither the notification nor the tile can answer anything. Everybody can turn it off, also on a locked phone. Turning it on needs an unlocked phone. The receiver for the restart is closed to other apps, and only Android itself can bind the tile.
- **Rust calls Android without Tauri for this.** A page cannot reach that way, because it is no command and no plugin.
- **Less protection needs a question as well:** another server or relay, allowing relays again, and longer limits for terminals. **A relay for one session** has a question of its own. The yes counts once, and only for the same thing again: the same files to the same device, the same code, port, chat or terminal. A page cannot use it for anything else, and "Direct only" stays on.
- **A saved port is only a name.** It holds the device, the number and the name, and gives no access. Opening it asks the other device like the first time, so a permission that was taken away stays away. Only a port that a session with a paired device uses can be saved, so a page cannot make one up.
- Files that another app shares with Punch are only taken by their content address, never by a path, which could point into Punch's own folder.
- **Updates (desktop) are off until the owner has made a key.** Without one in `tauri.conf.json`, Punch does not even look, and says so. With one: it looks when somebody asks for it, or after each start and once a day if that was switched on, and then it only says that there is something. The question before installing comes from Rust, in a window of its own. The signature is checked with the key in the installed app, and the version has to be part of the signature, so an old version cannot pass as a new one. Nothing older than the installed one is offered. Until the signature is checked, nothing is shown but a number like 1.2.3. Only https, at most 300 MB, and no page can call the updater itself. After a no, a page cannot make the question come back for a minute. A package of a Linux system is not replaced: Punch only says that there is a new one. On macOS, the system may ask for a password if the account may not change the folder with Punch.
- **The key for updates is in one job of the release only.** That job builds nothing, and neither does the one with the secrets for Apple, so no code of a dependency runs next to them, except the tool of Tauri that packs and signs. Every signature is checked with the key in the app before anything is published.
- **The local HTTP API gets none of this.** It cannot pair, approve, change permissions, or open or host a terminal. A program with its token is not a person.

## Limits against flooding

| What | Limit |
|---|---|
| Names for one reachable device | 64 |
| Reachable devices on the server | Counted separately from codes, so codes keep working when it is full |
| Messages the called device has not read yet | 8. After that the caller is dropped, never the called device |
| Messages for one call on the server | 64, 16 KB each (as today) |
| Time for a caller to connect and prove itself | 15 seconds |
| Failed or abandoned calls from one device | Growing pause, up to a minute |
| Guessing ports, which sends thousands of packets | Paired devices: only after a session was allowed, 3 times in 5 minutes for one device. One code for several people: see [there](#one-code-for-several-people) |
| Sessions at once for one device | 8 |
| One code for several people | 16 people at a time, 10 minutes, 5 wrong tries for all of them together |
| People who wait for their turn with one code | 16. Everybody has 8 seconds for each answer |
| What somebody can send who was not let in with such a code | 256 KB at a time |
| Typing a name and choosing files with such a code | 10 minutes |
| Questions at once | One for each device, 8 in total |

A paired device can still annoy: it can keep calling. Remove it.

## Versions

There is one version of the paired protocol. It is part of the name of the protocol (ALPN) and of the first encrypted message. A different version ends the call with a message that says which side is older. There is no fallback.

## What remains

| Risk | Why it stays |
|---|---|
| A person is talked into pairing and approving a terminal | Warnings help, but do not stop a convincing caller |
| Whoever gets a terminal has the account: files, saved passwords, Punch's own keys and permissions, and programs that stay | That is what a terminal is. Use a separate account on servers |
| Other programs of the same user can read Punch's key and list | No separation between them on desktop systems |
| Without a desktop keyring, the key is a plain file | Nothing better exists on every server |
| The host trusts what the phone said about its unlock key | Checking it (key attestation) depends on Google's certificates and does not work on every phone |
| Once the app may use the camera, a script that got into the page could open the screen for scanning without a tap | It is visible, never in front of a question, and gives the page nothing but a code of Punch, which it could also make up |
| The other device learns this device's IP address | Direct connections cannot avoid it |
| A stolen unlocked phone can send files, use shared ports and chat until it is removed | Asking for an unlock each time was judged too annoying. The receiving side is still asked about files and chats |
| Detached programs survive the end of a terminal | Same as SSH |
| A paired device can make this one send a few packets to up to 16 addresses, and thousands to one address once a session was allowed | Direct connections need addresses from the other side. The number is limited |
| A terminal window that does not use UTF-8 may read some characters as codes | Punch cannot see that setting. Consoles on Windows get Unicode in any case |
| On Windows, a terminal on an administrator account can become Administrator | UAC is not a boundary. Use a standard account, or a separate one |
| Whoever gets the pointer and the keyboard of a computer has the account, and can say yes to everything except to Punch | That is what they are. The sign, the shortcut and the limits in time make it visible and short |
| Script in the page of an open terminal can type into it | The page has to be able to type. It is kept apart from everything else |
| Script in the main page can share a port with a code, send files that are already picked, and write in open chats | These have no second question. The page loads nothing from outside and runs no added script, which is what has to stop it |
| On Android, the key of the device passes through the app's Java memory as text when it is loaded and saved, where it cannot be wiped | The bridge between Rust and Kotlin only carries text |
| The server can follow a device by its names, and a network can see that Punch is used | See [Finding a paired device](#finding-a-paired-device). Your own server avoids the first |
| A phone that stays reachable can be called at any time, also at night and when nobody looks at it. The server sees when it is online, day and night | It is what the setting is for. It is off at first, the question says so, and limits against flooding stay the same |
| While the app is closed, code of the app that reads from the network runs for much longer | Only paired devices get past the first message. The code is the same as while the app is open |
| Whoever holds an unlocked phone can turn staying reachable on with the tile, without the question, once somebody agreed to it before | It gives nobody any access, and a notification, the settings and the tile show it |
| Somebody shows a QR code of their own and talks a person into scanning it | It leads to the same questions as a code that was typed. Whoever scans it still has to say yes, and to compare the words when pairing |
| The question for a folder names its three riskiest files, not all | Nobody reads 10,000 names. The number of files, the size and the highest risk are checked against the full list |
| A risky file with a harmless ending is not noticed, also inside a folder | Punch goes by names and never looks inside files |
| A program that changes a file, keeps its length and sets back its time of change is not noticed on Windows. The same goes for writing through memory, as databases do, and for disks that keep the time only to two seconds | Reading the whole file again for every request would make large ones far too slow. The receiver notices, and does not keep the file |
| Empty folders do not count for the risk | Nothing in them can start |
| Whoever has a device that may send pictures without a question can put some here at any time, and one can attack the program that shows it, also when only a preview is made. A file can be something else than its name says, such as a list of addresses that a player opens | The question says so. It is off at first, and only a few kinds of files get through. Keep the system up to date |
| Such a device can also find out whether a file that it has is in the folder for received files, because Punch does not fetch it again | Otherwise a transfer that broke off would leave copies when it is tried again |
| Files that never arrive completely leave a part behind, also those that nobody was asked about | It is needed to go on later. It counts for the 1 GB a day |
| Text that was accepted for the clipboard can be a harmful command | The question says how many lines it is, and warns. Punch cannot know what somebody pastes where |
| A device that may find a phone can make it ring at a bad time, and learns from the battery when it is used and charged | Off at first, and off again with one switch. Three times a minute, and not for five minutes after somebody stopped it |
| If Android ends Punch while the phone rings, alarms stay that loud until Punch starts again | It lasts only half a minute, and the volume from before is kept on the phone |
| Whoever sees the screen of the computer reads the messages of the phone, and codes for signing in. Somebody with both the computer and a password could sign in with them | Off at first, and the question says so. Android 15 and later hide many such codes from apps like Punch, which nobody tested. Turn it off for a computer that others use |
| A phone that was taken over can show any text on the computer, for example "call this number" | It always starts with the name of the phone, and nothing opens |
| Everybody who sees the TV sees what is on the screen, also codes, questions of Punch and messages that come in. The TV itself could keep it | The window says so. Show one window instead of the whole screen |
| A device that may use the TVs near another one can show anything there at any time, and nobody is asked | Somebody near the TV may not have the helper in the hand. It is off at first, and ends with one switch |
| Google Cast does not notice if somebody in the same network changes the pictures on the way | It is how Google Cast works. They cannot see them, but they could make them unreadable |
| Anybody can guess the four digits that the server knows, and then end a code with wrong tries, or keep others waiting by saying nothing, again and again. This is true for every code | Nothing is lost but the code, and a new one takes a moment. The server slows it down for each address |
| Whoever has a code for several people can take all places, and learns the name and the IP address of the device that made it | The code is meant to be passed around |
| Somebody with such a code types the name of somebody else | The question says that names prove nothing, and the words settle it if both sides compare them |
| No limit to how much one person offers | The question shows the size before anything is sent |
| A link that somebody opens can lead to a harmful page | The question shows all of it before anything happens |
| With a shared clipboard, a password without a mark goes to the other device, and so does anything else that is private | The question says so. Only text, only to a device that somebody chose, and it is off at first |
| With a shared clipboard, the other device can replace what is on the clipboard here at any time, such as an address or a command right before somebody pastes it | Nobody can be asked each time without making it useless. The question says that it is replaced. Only turn it on for your own devices |
| Other programs of the same user can read the clipboard, and some keep what was on it | That is how clipboards work. Punch only asks them not to |
| On Android, the text also passes through memory that Punch cannot wipe, until the system reuses it | Texts of Java cannot be overwritten. Other apps cannot read that memory |
| Script in the main page can send the clipboard to a paired device that allows it, while a window of Punch is in front. It cannot turn on sharing, but turn it off | It never sees the text, and cannot make another device allow it. The page loads nothing from outside and runs no added script |
| Power that fails right after a folder arrived can damage small files in it | Waiting for the disk after each of thousands of files would take too long. A single file is written safely |
| People tap "They match" without comparing | Making one side pick the right words from three would help. It changes the approved mockups, so it is a suggestion for the owner |
| Whoever has the key for updates, or the account on GitHub together with the secrets, can run programs on every computer that installs an update | That is what an updater is. The key belongs into an environment that asks the owner each time, and in an offline copy. Installed apps cannot be told to stop trusting a stolen key |
| GitHub, or whoever can change its answer, can hide that there is an update, or offer an older one that is still newer than the installed one | Punch says when it cannot reach the releases, but cannot know what it is not told. The question names the version |
| GitHub sees the IP address of whoever looks for updates | Nothing about the person or the device is sent, but the file that is fetched shows the kind of system. It is off at first. A script in the main page could turn it on, but not install anything |
| Nobody independent has audited this. The review was done by an AI reviewer | An audit costs money and time. Worth it before promising security to others |

## Review

**30 December 2026, before any code for this was merged.** A reviewer that had only this file and the existing code found 4 high, 10 medium and 7 low problems. It was an AI, not an independent security firm.

| Found | Changed |
|---|---|
| High: whoever holds a terminal could block their own removal | Refuse and end first, write later; end everything if the list cannot be read |
| High: the page could approve on Android, and type into open terminals | Native dialogs, a separate page for the terminal, T7 corrected |
| High: output of the controlled computer was trusted | New threat T12 and a filter |
| High: wrong claim about UAC | Corrected, with a warning for administrator accounts |
| Medium: the list and its counter could disagree after a crash, or between programs | Fixed order and rules |
| Medium: removing and pairing again within a second kept the old session | Random number for each pairing and permission |
| Medium: conditions could change while someone was being asked | Checked again right before the start |
| Medium: job objects do not catch everything | Corrected |
| Medium: one caller could cut off all others at the server; limits did not protect codes | The caller is dropped instead; separate counts |
| Medium: calls need their own way in, not the one for codes | Described |
| Medium: privacy was overstated | T5 and the part about the server corrected |
| Medium: Windows keys could roam, macOS asks again | Kept on this computer only; described |
| Medium: Tauri does not separate windows by itself | Rules added |
| Low: encoding, link key, names, limits, log, fixed port | All added. Picking words from three choices was not adopted, see above |

The review of the finished code is in [What A3 found](#what-a3-found).

## What A3 found

**30 December 2026, before the code was merged.** Two reviewers read the finished code for pairing, permissions, terminals, the server and port guessing, without the author's explanations. **They were AI reviewers who only read the code. No outside party has audited it, and the owner has not reviewed it.**

They found no way in without the keys, no way to pass for another device or to repeat an old message, and no way to use one permission for something else. They found 3 high, 7 medium and 13 low problems. All high and medium ones are fixed, and all low ones but one.

| Found | Changed |
|---|---|
| High: the reason the other device gives for hanging up was printed as it came, so it could draw a false question on the screen | Errors no longer contain text from the other device or the server |
| High: the shell started before the other device opened its stream, and until then nothing could end it | The stream comes first, within 10 seconds, and removing, stopping and all limits work from the start |
| High: a `yes` typed for a chat or a file could approve a terminal that was asked about at that moment | A random number has to be typed for a terminal, and early or old input does not count |
| Medium (2): some modes of terminals got through the filter or stayed on afterwards | A list of allowed modes, all undone at the end |
| Medium: a device that did not read the output stopped the clock of the limits | The limits run on their own |
| Medium: ending `punch listen` could leave programs of an unattended terminal running, without an entry in the log | Punch waits for them, also when the system ends it |
| Medium: Windows would have taken a `conpty.dll` from the current folder, which can be the download folder | Only the system's own folder is searched while a terminal is opened |
| Medium: a file that was being received had a name that another device could reuse, and so overwrite it | The name depends on the device and the content, and only one transfer can have it open |
| Medium: port guessing started before a caller had proved itself | Only after a session was allowed, and not often |
| Low: services were not always recognised | More signs are checked. See the terminal's conditions for what is allowed on purpose |
| Low: keys typed while waiting went to the other computer | They are dropped |
| Low: input that a program did not read was left out, which could join two commands | The session ends instead |
| Low: a question that waited behind a chat kept others from asking | Questions that are over are dropped |
| Low: a caller that never connected kept the others waiting for two minutes | 15 seconds, and a growing pause |
| Low: a connection that failed was used for the next caller | Always a new one |
| Low: only terminals had a pause after a refusal | Files and chats too |
| Low: one device could push everybody else's entries out of the log | Each one pushes out its own first |
| Low: a missing settings file started an empty list | It counts as damaged |
| Low (3): invisible characters in names, names like Punch's own files, and codes in error texts of the server | Refused or removed. The question for a terminal also shows when the device was paired |
| Low: terminals that do not use UTF-8 | Not fixed, see [What remains](#what-remains) |

A third AI reviewer then checked the fixes, before the merge. It found two that had broken something, and several that were not complete. All of this is fixed as well:

| Found | Changed |
|---|---|
| Medium: many Linux desktops give everybody the right to wake the computer, which counted as rights of root | That one is ignored |
| Medium: with "direct only", paired devices could no longer guess ports, because each side waited for the other | They agree first, possibly over a relay and always encrypted, and send nothing of the session before the direct connection is there |
| Low: a device that gave up a question counted as refused | Only a no, or no answer, counts |
| Low: a link and the tab stops could stay changed after a terminal, and the cursor moved | Undone, kept, or not let through |
| Low: closing the window on Windows left the end of a terminal out of the log | Punch notices this too |
| Low: a device could get a pause although it did nothing wrong | Only its own failures count |
| Low: a very long paste into a slow program ended the terminal | It waits up to a minute |
| Low: errors could still repeat readable words of the server or the other device | Fixed texts only |
| Low: two names could differ only in the kind of a space | Spaces are made equal |

Tests cover the fixes where a test can cause the problem. Not covered by a test: the search for `conpty.dll`, ending through the system's own signals, and recognising a service.
