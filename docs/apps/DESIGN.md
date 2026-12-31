# Design rules for the apps

**Status: approved on 29 December 2026, made livelier on 30 December 2026.** Both apps follow these rules.

The look comes from `dashboard/src/app.css`: near-black and warm white, with Roman capitals then. The first version of the apps also took its thin lines, square corners and typewriter text, and felt like an old website. The owner asked for something modern and a little playful that keeps the philosophy: few things, one colour, honest words. **Legibility wins over every effect.**

## Principles

1. **One main action per screen.** Everything else is quieter.
2. **Say what the other side will be able to do**, before asking for approval.
3. **Show what is running**, and keep the stop button next to it.
4. **Never rely on colour, sound or motion alone.** Use a word as well.
5. **Everything starts at home.** Two large shapes, Send and Receive, fit into each other like the two sides of a connection. Whoever turns one turns both. Chat, Terminal and Ports are three small shapes below. Both apps have the same home, and other pages only add comfort.
6. **Show less, hide nothing.** What only some people need (fingerprints, the punch command, dates) is behind "Details". What somebody has to know before saying yes never is.
7. **Do not claim more than is true.** "Encrypted, through a relay" is a fact. "100% secure" is not.

8. **Few things, and large.** Empty space belongs around the shapes, not next to a narrow column. No frames, no lists where shapes do, and no sentence that only repeats what can be seen.

## Colour

Contrast was calculated against `#080808`. WCAG asks for 4.5:1 for normal text, and 3:1 for large text and for the outline of controls.

| Token | Value | Contrast | Use |
|---|---|---|---|
| `bg` | `#080808` | | Background |
| `text` | `#f0ece4` | 17.0 | Main text, main button |
| `text-2` | `#f0ece4` at 68% | 8.0 | Secondary text |
| `text-3` | `#f0ece4` at 54% | 5.4 | The faintest text allowed |
| `control` | `#f0ece4` at 40% | 3.3 | Outline of switches and boxes to tick |
| `card` | `#141413` | | Groups and lists on the phone, what is folded away |
| `raised`, `raised-2` | `#201f1d`, `#2d2b28` | | Buttons and fields, and what is touched |
| `stone` | `#6f6b64` | | The wall in drawings |

Surfaces of a slightly lighter tone separate things, not lines. The tests of both apps measure the contrast of every text on its real surface.

**The dashboard cannot be copied as it is.** Most of its small labels use 35% or less, which gives 2.8:1 at best, at 9 to 11 px.

**One warning colour, `#e8b04b` (10.3:1).** It is used only for high-risk files, live shell sessions and destructive actions, always with a word. Without it, "someone is controlling this computer" looks like any other label.

The apps are dark only in v1. They must still work with the system's high-contrast settings.

## Type

| Use | Font | Smallest size |
|---|---|---|
| Titles, the names of the main actions | Punch Sans 700 to 800, letter spacing -0.01em | 16 px |
| Buttons, text, lists, forms | Punch Sans 400 to 600 | 15 px desktop, 16 sp Android |
| Small notes | Punch Sans | 13 px desktop, 14 sp Android |
| Codes | Punch Code 700 | 40 px desktop, fills the width on Android |
| Verification words, fingerprints, addresses, commands, terminal | Punch Code | 13 px |

- **Why these.** The first design used Cinzel, Roman capitals that few people liked, together with Courier Prime and the font of the system. The owner asked for a better one on 30 December 2026. The round ends of Punch Sans fit the waves of the shapes, and all systems now look and measure the same.
- **Where they come from.** Punch Sans is Google Sans Flex with round ends, and Punch Code is Google Sans Code. Both are reduced to what the apps use, 95 KB together. Their licence (OFL 1.1) allows that, and reserves no name. "Google Sans" is a trademark, so the changed files have names of their own. `src/shared/fonts/build.py` makes them again. The licences are installed with the apps.
- **In the windows of Android.** Punch's own questions and the camera have the same fonts, as one file for each weight (281 KB together). What Android draws itself keeps the font of the phone: its permissions, unlocking, notifications and the tile.
- Both cover Latin letters only. Names, chat and terminal text in other scripts come from the fonts of the system.
- Numbers that change, such as progress, all have the same width.
- Codes and whatever a machine reads are always in Punch Code. It tells `0` and `O`, and `1`, `l` and `I` apart.
- The dashboard has the same fonts and serves them itself. Before, it only named its fonts, so most people saw others. The website still names Cinzel.
- Text follows the system font size, and screens still work at 200%.

## Shapes and motion

`src/shared/alive/` holds all of it, without a library.

- **The wall.** Two soft shapes with a wall between them show where a connection stands: alone, looking, knocking at the same time, through a gap, or over the top with a relay. The words next to it say the same.
- **Files leave in drops.** The large shape is what is still here. Drops go out through the camera of a phone, or through the upper edge of the screen, and arrive on the other side the same way. A drop is a part that really arrived, so nothing drips when nothing moves. The percentage is always there as text.
- **Every name has a shape**, which is the same on all devices. It helps to find one in a list. It proves nothing, and no question shows it.
- Things move on springs: what is touched changes its corners and takes room from its neighbours. Pages arrive from where the person went.
- A shape turns or breathes only while something is going on, or for a short time after the last input. After 30 seconds without input everything rests, so that it costs no battery.
- "Reduce motion" stops all of it, and every state can still be read.
- **Questions never move**, and have no texture or drawing.
- Grain sits behind the content. It is off for "reduce motion" and high contrast.
- **The guide** ("How it works") explains the wall, the code, knocking, the yes and pairing in five steps that people do themselves. It is offered once on the first page, and stays in the settings.

## Space and controls

- On the desktop, every page has two halves: what it is about, and what can be done. Devices are shapes side by side. A code is as wide as its page. The pair on the first page leans over until it fits well into the window.
- **How large.** The first desktop filled the window, and people found its shapes and its text too large. Since 31 December 2026 both are about a fifth smaller, but not the text that was small already:

  | On the desktop | Size |
  |---|---|
  | Page title, title of a group | 28 px, 20 px |
  | "Send" on the first page | up to 48 px |
  | Code | up to 112 px, always on one line |
  | Progress | up to 72 px |
  | Main buttons | 48 px high, 15 px text |
  | Text, small notes | never under 15 px and 13 px |

- **Smaller must not mean emptier.** A page is at most 66 rem wide, and stands in the middle of a large window together with its title. Shapes grow a little with the window, up to 0.9 of what they were. The three small shapes stay right under the pair. Room that is left stays free: it is not filled with labels.
- The way around is four symbols at the side, and a mark that rolls from one to the next. Their names are in the tooltip and for screen readers.
- Steps of 4 px. Things that belong together lie close to each other, 3 or 4 px, with almost square corners inside and round ones outside.
- Android controls are at least 48 × 48 dp. Desktop controls are at least 32 px high.
- Keyboard focus is a 2 px `text` outline and is always visible.
- Dragging always has a button that does the same.

## Shared parts

### Code

`7421-K7M-Q2X`, in three groups. Show what it is for, that it works once, and that it stops working when you cancel. Offer Copy and Share. Never show it in a notification, in history or in the app switcher's preview.

### Accept

Shown in this order:

1. Who: a paired device's name, or "The person who gave you this code"
2. The warning, if there is a reason for care
3. What: file name in full, size, and the risk as a word with a reason. Risky files first
4. "Details": where it is saved, the file fingerprint with "The sender should see the same", and that no answer means no
5. **Decline** and **Accept**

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

Each mockup is one HTML file per direction that works without a network, including its fonts. Mark anything invented as an example. They show the look before 30 December 2026. On desktop, D3 also has to work as a normal window, because some Linux desktops show no tray.
