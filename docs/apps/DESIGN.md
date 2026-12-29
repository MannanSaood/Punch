# Design rules for the apps

**Status: approved on 29 December 2026.** Both app tracks follow these rules. Layout and navigation are free; these rules are not.

The look comes from `dashboard/src/app.css`: near-black, warm white, thin lines, Roman capitals and typewriter text. **Legibility wins over every effect.**

## Principles

1. **One main action per screen.** Everything else is quieter.
2. **Say what the other side will be able to do**, before asking for approval.
3. **Show what is running**, and keep the stop button next to it.
4. **Never rely on colour, sound or motion alone.** Use a word as well.
5. **Do not claim more than is true.** "Encrypted, through a relay" is a fact. "100% secure" is not.

## Colour

Contrast was calculated against `#080808`. WCAG asks for 4.5:1 for normal text, and 3:1 for large text and for the outline of controls.

| Token | Value | Contrast | Use |
|---|---|---|---|
| `bg` | `#080808` | | Background |
| `text` | `#f0ece4` | 17.0 | Main text, main button |
| `text-2` | `#f0ece4` at 70% | 8.4 | Secondary text |
| `text-3` | `#f0ece4` at 55% | 5.5 | The faintest text allowed |
| `control` | `#f0ece4` at 40% | 3.3 | Outline of buttons, fields and switches |
| `line` | `#f0ece4` at 14% | 1.4 | Decoration and separators only |
| `surface` | `#f0ece4` at 6% | | Raised areas, selected rows |

**The dashboard cannot be copied as it is.** Most of its small labels use 35% or less, which gives 2.8:1 at best, at 9 to 11 px.

**One warning colour, `#e8b04b` (10.3:1).** It is used only for high-risk files, live shell sessions and destructive actions, always with a word. Without it, "someone is controlling this computer" looks like any other label.

The apps are dark only in v1. They must still work with the system's high-contrast settings.

## Type

| Use | Font | Smallest size |
|---|---|---|
| Titles | Cinzel 600 to 900, letter spacing up to 0.12em | 20 px |
| Buttons, tabs | Cinzel 600, letter spacing up to 0.08em | 13 px desktop, 14 sp Android |
| Text, lists, forms | Courier Prime 400 and 700 | 15 px desktop, 16 sp Android |
| Small notes | Courier Prime 400 | 13 px desktop, 14 sp Android |
| Codes | Courier Prime 700 | 40 px desktop, fills the width on Android |
| Terminal | Courier Prime 400, size can be changed | 13 px |

- Package both fonts with the apps. They have an open licence (OFL). The dashboard only names them, so most people see a substitute.
- Both cover Latin letters only. File names, chat and terminal text need a system fallback for other scripts.
- Never put file names, device names, codes or addresses in Cinzel.
- Text follows the system font size, and screens still work at 200%.

## Texture and motion

- Grain and scanlines sit behind the content, not over it. Leave them off the terminal, codes and approval screens.
- Turn them off for "reduce motion", high contrast and battery saver.
- Transitions take at most 150 ms. Only a live session may pulse, and "reduce motion" stops it.
- Desktop uses the crosshair cursor, with the normal text cursor in fields and the terminal.

## Space and controls

- Steps of 4 px. Square corners, one-pixel lines.
- Android controls are at least 48 × 48 dp. Desktop controls are at least 32 px high.
- Keyboard focus is a 2 px `text` outline and is always visible.
- Dragging always has a button that does the same.

## Shared parts

### Code

`7421-K7M-Q2X`, in three groups. Show what it is for, that it works once, and that it stops working when you cancel. Offer Copy and Share. Never show it in a notification, in history or in the app switcher's preview.

### Accept

Shown in this order:

1. Who: a paired device's name, or "The person who gave you this code"
2. Risk, as a word with a reason
3. What: file name in full, size, type. Risky files first
4. File fingerprint, with "The sender should see the same"
5. **Accept** and **Decline**

- Closing the sheet or running out of time means Decline.
- Accept never has the focus, so that typing cannot accept anything. For high-risk files, Decline is the button that stands out.
- Long names wrap. The ending must stay visible, because `photo.jpg.exe` depends on it.
- Show hidden and right-to-left control characters in names as visible marks.

### Pairing

Three steps: enter the code, compare the words, choose permissions.

- Both devices show the same words at the same time. Ask people to compare them face to face or on a call.
- The buttons say "They match" and "They do not match". There is no "Skip".
- A device waiting for approval appears as "Needs approval" and can do nothing.
- Permissions start off. Each is a sentence: "Can open a terminal on this computer".

The words detect someone else on the line. They do not help if you approve a stranger who has the code, so the screen also asks: **"Did you start this?"**

### Shell

- **Host:** a bar with the warning colour stays visible: who is connected, for how long, and **Stop**. The kill shortcut is written on it.
- **Controller:** the name of the computer is always visible.
- Terminal output is untrusted. It must not change the window title, open links, or write to the clipboard.

### Active now

One row for each session: icon, name, device, direct or relay, progress or duration, **Stop**.

### Words we use

| Say | Not |
|---|---|
| Direct | P2P, hole punched |
| Trying a direct connection | Connecting, for everything |
| Through a relay (encrypted) | Fallback |
| Remove device | Revoke token |
| Verification words | Fingerprint, for a device |
| File fingerprint | Session fingerprint |
| Waiting for the other device | Pending |

## States every screen needs

- **Empty:** one sentence and the main action.
- **Loading:** say what is happening. Before a code appears, Punch reads the whole file, which takes time for large ones: "Checking the file".
- **Error:** what happened, whether anything was lost, what to do now. The core has separate reasons for a wrong code, a cancelled code, a busy code and a device that left. Use them.
- **Offline:** say so, and keep history and settings usable.
- **Relay:** say why, if it is known, and that Punch keeps trying: "Your network blocks direct connections. Still trying." Link to the network check.
- **Lost connection:** "The code still works. Try again on the other device."

## Mockups

All directions show the same content, so that they can be compared:

- Sender `Studio PC`, phone `Pixel`, server `Home server`
- Code `7421-K7M-Q2X`
- `invoice.pdf` (2.4 MB, no known risk) and `setup.exe` (42 MB, high risk)
- Port 8096, "Jellyfin"

Each mockup is one HTML file per direction that works without a network, including its fonts. Mark anything invented as an example. On desktop, D3 also has to work as a normal window, because some Linux desktops show no tray.
