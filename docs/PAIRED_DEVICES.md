<p align="center">
  <a href="../README.md"><img src="assets/punch-logo.svg" width="520" alt="Punch"></a>
</p>

# Paired devices and remote terminals

Codes are for once. If two devices belong to you, or to someone you trust, pair them. After that they find each other without codes.

**Pairing by itself allows nothing.** You choose on each device what the other one may do there.

## Pair two devices

```bash
# On the first device
punch pair
# Code: 7421-K7M-Q2X

# On the second device
punch pair 7421-K7M-Q2X
```

Both show the same four words, for example `ladder  orbit  velvet  sunset`. Compare them, then type `yes` on both. Different words mean that somebody is in between: say no.

If someone else asked you to pair and you do not know why, say no.

## Allow something

```bash
punch devices                              # who is paired, and what each may do here
punch devices allow "My phone" files chat
punch devices deny "My phone" chat         # also ends a chat that is open
punch devices show "My laptop"             # what this device may do on the other one
```

| Permission | The other device can | You are asked |
|---|---|---|
| `files` | Offer files | Every time |
| `find` | Make this phone ring, and see its battery. Only phones can do that: `punch devices ring <device>` | Never |
| `clipboard` | Send text for your clipboard. It never gets to read it, unless you share the clipboard with it in the app. `punch listen` has no clipboard and shows the text instead, and the command cannot send any | Every time |
| `tv` | Look for TVs near this computer, and show its screen on them. Only the app does this, not `punch listen` | Never |
| `ports` | Use the ports that you share with it | No, sharing the port was the answer |
| `chat` | Start a chat | Every time |
| `terminal` | Ask for a terminal | Every time, unless you allowed it without asking |
| `media` | Play, pause and change the volume of this computer. Only the app does this, not `punch listen` | Never |
| `control` | Use the pointer and the keyboard of this computer. **That is full control of your account.** Only the app does this, not `punch listen` | Every time |

## Be reachable

A device can only be reached while this runs:

```bash
punch listen
punch listen --share 3000="My phone"       # let that device use port 3000
punch listen --dest ~/Downloads            # where accepted files go
```

Then, on the other device:

```bash
punch send photo.jpg --to "My laptop"
punch chat "My laptop"
punch forward use "My laptop" 3000
punch shell "My laptop"
```

If a file of the same name exists, `punch listen` keeps both. After a no, the device has to wait 30 seconds before it can ask for the same thing again.

## Terminals

**A terminal is full control of the account on that computer**: every file, every saved password, and programs that keep running afterwards. Punch does not limit what is done with it, and does not pretend to.

So it is off until you do all of this on the computer that is to be controlled:

```bash
punch devices terminals on                 # terminals at all
punch devices allow "My phone" terminal    # for this device
punch listen                               # and approve each one here
```

- Every terminal is asked about. To allow it, type the number that the question shows. No answer within two minutes means no.
- It ends after 10 minutes without typing and after 60 minutes in total. Change that with `--idle-minutes` and `--max-minutes`, up to 8 hours.
- Only one can be open at a time.
- `punch stop` ends it at once, and so does Ctrl+C in `punch listen`.
- On the controlling side, leave with `exit` or Ctrl+].
- `punch devices history` shows who had a terminal, when and for how long. What was typed is never recorded.
- Android can control a computer, but can never be controlled.

**Punch refuses to offer a terminal as root, as Administrator or as a Windows service.** There is no way around that, on purpose. Two things still lead there:

- **`sudo` without a password** makes the terminal a root terminal. Punch cannot see that reliably.
- **On Windows, an administrator account** can become Administrator without anybody at the screen noticing. Punch warns about it. A standard account avoids it.

### A computer that nobody sits at

```bash
punch devices unattended "My laptop" --hours 12
punch devices unattended "My laptop" --off
```

For that time the device gets a terminal without anybody being asked. It always expires: after at most 24 hours, or 30 days for a phone that asks for a fingerprint each time.

**Use a separate account for this**, one that can reach only what it has to. That is the only limit the system really enforces:

```bash
sudo useradd --create-home punch
sudo -iu punch punch pair
```

## Give a device your own name

```bash
punch devices rename "Pixel 9" "My phone"
```

In the apps, press the pencil next to its name. Only this device uses the name, and the other one does not learn it. Two devices cannot have the same name. What the device called itself stays visible under its details, and pairing it again keeps your name.

## Remove a device

```bash
punch devices remove "My phone"
```

It works at once and without a network, ends everything the device is doing here, and does not ask the other side. To come back, it has to be paired again. **It does not undo anything.** After losing a device that had a terminal, treat the computer as if a stranger had used it.

## Where it is kept

| File in `~/.punch` | Contents |
|---|---|
| `devices.punch` | The paired devices, encrypted |
| `devices.json` | Where the key of this device is kept |
| `devices.key` | The key itself, only if the system has no place for it |
| `logs/terminal.json` | Who had a terminal here |

The key of this device is kept by Windows Credential Manager, the macOS Keychain or the Secret Service on Linux. A Linux system without one, such as most servers, uses a file that only you can read. `PUNCH_KEY_STORE` can be set to `system` or `file` before the first pairing.

If the list is damaged or an old copy is put back, no paired device can connect. `punch devices reset` starts again without any.

## What to know

- With `PUNCH_UDP_PORT` set, only one session at a time is possible, which includes waiting in `punch listen`.
- The local HTTP API cannot pair, change permissions or open terminals.
- The signalling server can see when a device is reachable and from which address, but not what for, and not who it is. Your own server avoids that.
- An outside party has not audited this. The design, its limits and what remains risky are in [SECURITY_DESIGN.md](apps/SECURITY_DESIGN.md).
- With `--direct-only`, paired devices may still use an encrypted relay to prove who they are and to say what they want, such as the names of the files. Everything after that waits for a direct connection, or fails.
