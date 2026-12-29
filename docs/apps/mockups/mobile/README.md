# Android mockups

**M1 was approved on 29 December 2026.** M2 and M3 are kept for reference.

Three clickable mockups of Punch for Android. They work without a network.

- [`index.html`](index.html): all three side by side, on the same screen
- [`m1.html`](m1.html): **M1 Two actions**
- [`m2.html`](m2.html): **M2 Devices first**
- [`m3.html`](m3.html): **M3 Console**

Each file has a list of its screens, switches for large text, reduced motion and high contrast, and a "Simulate" button for things the other side does. In M3 you can also type, for example `receive 7421-K7M-Q2X`.

Names, codes, words, sizes and speeds are examples. Nothing here is connected to Punch.

## Comparison

| | M1 Two actions | M2 Devices first | M3 Console |
|---|---|---|---|
| Start screen | Send and Receive, with Terminal, Ports and Chat below them | List of paired devices | A log, eight command buttons and a command line |
| Navigation | Four tabs; each flow is one step per screen | Device, then its thread; three buttons at the bottom of the list | Numbered windows, as in tmux |
| Where things happen | On their own screen | In the thread of the device | In the log; approvals replace the command line |
| Taps to get a code, file already ticked | 2 | 3 | 2 |
| Taps to send to a paired device, file already ticked | 4 | 3 | 4 |
| Taps to ask for a terminal | 2 | 2 | 1, for Studio PC only |
| Taps to open a port on another device | 2 | 4 | 3 |
| Taps to chat with a paired device | 2 | 1 | 1, for Studio PC only |
| Best for | Someone who was just given a code | Someone with their own computers | Someone who uses the Punch CLI |
| Weak point | Things you do with one device are spread over several lists | A first-time user has no devices, so the start screen is nearly empty | Looks difficult; long results push each other out of view |
| Work to build | Least | Most: one thread for four kinds of events | Medium: a command parser and a tappable form of every command |

Taps are counted from the start screen, without the unlock step.

## Recommendation: M1

1. Most first uses are "someone gave me a code". M1 answers that with one large button and needs no explanation.
2. It works before anything is paired. M2 only becomes good after pairing.
3. Each approval has the screen to itself, and it is the least new code.

M2 is the better choice if you expect people to use Punch mainly between their own devices. M3 suits CLI users, but it would put off everyone else.

### Changed after feedback, 29 December 2026

The project owner prefers M1, but found the way to ports and chat too complex, and could not tell whether the white bar above Home belonged to Home or to Terminal.

- Terminal, Ports and Chat are on the start screen. Each opens one list, and a tap on a device starts it: start screen, feature, device.
- Ports and Chat also offer a code for someone who is not paired. "Something else" is gone from Send.
- Opening a port from the list no longer asks a second time. A port that someone else offers still does.
- The marker of the current tab is under its word, inside the tab. Terminal, Ports and Chat are boxed, so they do not look like tabs.

## Rules that came out of the checks

These are in all three mockups and should go into the app whichever one is chosen.

- **If an approval does not fit on the screen, its buttons come after the text.** At 200% text, a fixed Accept button was visible while the "High risk" box was not, and "They match" was visible before all the words were.
- Only the Accept button accepts. Back, Close and Escape never do.
- On a high-risk file, Decline is the filled button and has the focus.
- The lock screen shows "Receiving a file", never the name. No notification shows a code.

## Research and how it is used

Builds on [`RESEARCH.md`](../../RESEARCH.md). "Summary" means only a search summary was read, not the page.

| Source | What it says | Used in |
|---|---|---|
| [Android: layout basics](https://developer.android.com/design/ui/mobile/guides/layout-and-content/layout-basics) | Keep primary navigation within reach | M1 tabs, M2 bottom buttons, M3 command buttons |
| [Android: system bars](https://developer.android.com/design/ui/mobile/guides/foundations/system-bars), [edge-to-edge](https://developer.android.com/design/ui/mobile/guides/layout-and-content/edge-to-edge) | No touch targets under the gesture bar | All: a free strip at the bottom |
| [Android: predictive back](https://developer.android.com/design/ui/mobile/guides/patterns/predictive-back) | Back must show where it leads | M1 steps, M2 sheets: back returns one level |
| [Android: accessibility](https://developer.android.com/design/ui/mobile/guides/foundations/accessibility) | 48dp targets, 4.5:1 contrast, scalable text | All |
| [Android: receiving shares](https://developer.android.com/training/sharing/receive) | Let people confirm what they share; targets are often a person | All: "Shared from another app" lists paired devices, then "get a code" |
| [Android: notifications](https://developer.android.com/design/ui/mobile/guides/home-screen/notifications) | Progress with a cancel action; a separate version for the lock screen | All: notification screen |
| [Android: biometric login](https://developer.android.com/identity/sign-in/biometric-auth) | Use the system dialog | All: before a terminal opens |
| [Android: protecting activities](https://developer.android.com/security/fraud-prevention/activities) | `FLAG_SECURE` hides a screen from screenshots and recent apps | For the app: code, words and terminal |
| [Quick Share](https://support.google.com/android/answer/9286773) | Sender and content, then Accept or Decline | Accept sheet in M1 and M2 |
| [Quick Share redesign, 9to5Google](https://9to5google.com/2025/09/24/quick-share-fullscreen-redesign/) (summary) | Separate Send and Receive | M1 start screen |
| [Taildrop](https://tailscale.com/kb/1106/taildrop) | Share to a device, progress next to it | M2 list and thread |
| [Magic Wormhole](https://magic-wormhole.readthedocs.io/en/latest/welcome.html) | Name and size before consent; one-time codes | All: accept, code |
| [Bitwarden fingerprint phrase](https://bitwarden.com/help/fingerprint-phrase/) | Compare words over a second channel | All: "face to face or on a call" |
| [ConnectBot changes](https://github.com/connectbot/connectbot/blob/HEAD/CHANGELOG.md) | Terminal keys visible by default; the list shows which sessions need attention | Key rows in all; M2 list, M3 windows |
| [Termux](https://github.com/termux/termux-app) | Two rows of keys; Android 12 and later may stop background processes | Key rows; notification while something runs |
| [NN/g: bottom sheets](https://www.nngroup.com/articles/bottom-sheet/) | Short tasks, a visible close button, never stacked | M2 |
| [NN/g: confirmation dialogs](https://www.nngroup.com/articles/confirmation-dialog/) | Name the outcome on the button | All: "Remove device", "Keep both", "Use 42 MB" |
| [NN/g: progress](https://www.nngroup.com/articles/progress-indicators/) | Percent and time left for long waits; allow stopping | All |
| [Smashing: one-hand use](https://smashingmagazine.com/2020/02/design-mobile-apps-one-hand-usage/) (summary) | The bottom centre is easiest to reach | Main buttons at the bottom |

Not read: JuiceSSH (site did not answer), the Winden FAQ and Material 3 pages (no readable text).

## What was checked

In a desktop browser, on all screens of all three:

- 360 x 800 at normal and 200% text, and with reduced motion plus high contrast; 412 x 892 at normal and 200% text
- By script: content wider than the screen, cut-off buttons, targets under 48px, text under 14px, contrast under 4.5:1, buttons without a name
- By script with real clicks and keys: receive, wrong code, send, relay, direct only, pair, words that do not match, permissions off at the start, remove, terminal, ports, sharing a port, chat, sending to a paired device
- No network requests, no script errors, no moving parts with reduced motion

**Not checked:** a real phone, TalkBack, the Android back gesture, the on-screen keyboard covering fields, landscape, tablets, other languages, and people who have not seen Punch before.

## Needs work in the core

The mockups show these, but Punch cannot do them yet:

- One box that accepts any code: file, port or chat
- "Reachable" for a paired device, pairing, permissions and terminals (track A decides how; the number of words is also its decision)
- Several files at once, "Keep both", "Direct only", continuing after a lost connection, and the network check

The real app uses the Android file picker instead of the short file list shown here.

## Changing the mockups

Edit the files in `src/`, then run `python build.py` there. Fonts: Cinzel and Courier Prime, SIL Open Font License 1.1, reduced to Latin letters. The licence texts are in `src/fonts/`.
