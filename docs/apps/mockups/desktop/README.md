# Desktop mockups (step C1)

**D1 was approved on 29 December 2026.** D2 and D3 stay here for comparison.

Three clickable mockups. Each is one HTML file that works without a network. Everything in them is example data: nothing is sent and no connection is made.

| | File | Organised by | How you move around |
|---|---|---|---|
| D1 | [d1-sidebar.html](d1-sidebar.html) | Task: send, receive, ports, terminal | Sidebar with seven pages. Running sessions stay in a bar at the bottom |
| D2 | [d2-three-panes.html](d2-three-panes.html) | Device: what happened with Pixel, what it may do | Device list, a timeline for the device, and its details. Requests appear in the timeline |
| D3 | [d3-compact.html](d3-compact.html) | What you type: a code, a command or a device | One input in a small window at the tray icon. It can also be a normal window |

The light bar at the top is not part of the app. **Screen** opens any of the 66 screens and states. **System**, **Connection**, **Window** and **Text** change the example. A link such as `d1-sidebar.html#shell-ask` opens one screen.

You can also just use them: drop a file, press `Ctrl+O` or `Ctrl+E`, type the code `7421-K7M-Q2X`, or press `Ctrl+Alt+K` while Pixel controls the computer.

## Recommendation: D1

D1 is the best start for version 1:

- **It works on the first day.** Send and Receive are the first things on screen. D2 is built around paired devices, which a new user does not have, and pairing still depends on Track A.
- **Nothing is hidden.** The sidebar shows everything Punch can do. In D3 you have to know what to type, or read a list.
- **Requests are hardest to miss.** They cover the window, and they fit in a 640 × 540 window without scrolling. In D2, and in D3 at its smallest, the terminal request has to be scrolled.
- **It does not depend on the tray.** Windows and macOS can hide the icon, and some Linux desktops have none.

I would take one idea from each of the others:

- From D2: show running sessions and past activity on the device's own page.
- From D3: the `Ctrl+K` input, as a Later feature. It is quick for people who use Punch every day.

This is a judgement from the research and from using the mockups. Nobody else has tried them yet.

## Comparison

| | D1 sidebar | D2 three panes | D3 compact |
|---|---|---|---|
| First use, no paired devices | Best | Weak: the list is almost empty | Good |
| Many devices, used daily | Good | Best: everything about a device in one place | Good |
| Speed for someone who knows it | Good | Good | Best |
| Discovering ports, terminal and chat | Best | Good, after choosing a device | Weak |
| Small window | Good: sidebar becomes icons, every request fits | Weakest: one pane at a time | Good: made for it, but long requests scroll |
| Seeing what is running | Always, at the bottom | Always, under each device | On the first screen; the tray shows a count |
| Terminal space | Good | Narrow: three panes | Good: the window widens |
| Tab stops per screen, on average | 15 | 15 | 7 |
| Main risk | Looks ordinary | Most to build, and it needs pairing | A tray icon people cannot find; the input needs careful work for screen readers |

The bar that says someone controls this computer is the same in all three. It is on every page, with **Stop** and the shortcut.

## Research

This adds to [RESEARCH.md](../../RESEARCH.md). "Summary" means that I read a search summary, not the page itself.

| Source | What it says | Used in |
|---|---|---|
| [Windows navigation view](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview) | Left navigation suits 5 to 10 equal sections. Icons only in medium windows | D1: seven pages, icons only when narrow |
| [Windows keyboard accelerators](https://learn.microsoft.com/en-us/windows/apps/develop/input/keyboard-accelerators) | Show shortcuts where the command is | All: beside commands, in tooltips, and listed in Settings |
| [Windows notification area](https://learn.microsoft.com/en-us/windows/win32/uxguide/winenv-notification) (old guide) | Icons are hidden by default. Quitting should remove the icon | All: Quit really quits, and warns if something is running |
| [Apple: the menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar) | macOS hides menu bar icons when space is short | D3 also has a normal window |
| [Tailscale, March 2026](https://tailscale.com/blog/macos-notch-escape) | Its icon was hidden behind the notch, and people thought the app had not started. It added a normal window | The main reason not to recommend a tray-first app |
| [AppIndicator for GNOME](https://extensions.gnome.org/extension/615/appindicator-support/) | GNOME may need an extension to show tray icons | "Linux without a tray" in all three |
| [Apple: sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) | At most two levels. Nothing critical at the bottom of a sidebar | D1: one level. D2: sessions sit under their device |
| [Apple: split views](https://developer.apple.com/design/human-interface-guidelines/split-views) (summary) and [libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.OverlaySplitView.html) (summary) | List, content and details; panes give way in narrow windows | D2: three panes, then two, then one |
| [GNOME: utility panes](https://developer.gnome.org/hig/patterns/containers/utility-panes.html) | `F9` shows and hides a side pane | D2 |
| [GNOME: dialogs](https://developer.gnome.org/hig/patterns/feedback/dialogs.html), [Apple: alerts](https://developer.apple.com/design/human-interface-guidelines/alerts), [W3C: modal dialogs](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) | Buttons name the action. Enter must not do something that cannot be undone. Focus starts on the safe choice | All requests: **Decline** or **Keep** has the focus when the risk is high |
| [W3C: combobox](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) and a [WebKit bug](https://bugs.webkit.org/show_bug.cgi?id=231724) | How a typed list should work, and that VoiceOver had problems with it | D3, and its main risk |
| [VS Code port forwarding](https://code.visualstudio.com/docs/debugtest/port-forwarding) | A list of ports with their actions beside them | The local service picker |
| [RustDesk](https://github.com/rustdesk/rustdesk/pull/17883) (summary) | Its host window could hide, and people lost **Accept** and **Disconnect** | **Stop** is in a bar on every page, and the shortcut always works |

I found nothing usable about how Teleport, TeamViewer or AnyDesk show a session to the person being controlled.

## What was checked

In Chrome on Windows, on the final files, with scripts that load every screen. I also looked at about 90 pictures of screens.

| Check | Result |
|---|---|
| 66 screens × 5 set-ups × 3 mockups (normal, small, 200% text, Linux, small macOS with 200% text) | No script errors, no text outside the window, no text below 4.5:1 contrast, no control lower than 32 px |
| `Tab` through every screen, normal and small window | Reaches every control, never gets stuck, focus always visible |
| Whole tasks by keyboard alone, with reduced motion: send, receive, decline, pair, permissions, ports, terminal, being controlled, chat, remove, tray | 146 of 146 checks pass |
| Approvals | Enter does not accept a high-risk request or one that has just appeared. `Esc` declines |
| Dropping a real file | Works. Only its name and size are read |
| Network requests | None |
| High contrast and forced colours | Looked at one screen in D2 |

Known limit: in a 640 × 540 window with 200% text, the fixed bars leave little room, and some titles start at the lower edge. Everything can still be reached by scrolling.

**Not checked:** a screen reader, macOS or Linux, other browsers or the web views that the app would use, and other people using the mockups. The Windows, macOS and Linux frames only imitate those systems. `Ctrl+Alt+K` works only while the page has the focus; a system-wide shortcut has to be proven in C2.

## Points to decide or build later

- **"Someone with your code"** is the approved wording, but it reads oddly when you typed *their* code. "The person who gave you this code" would be clearer there.
- **One Receive box** for files, ports and chats needs a change in `core`. Today each code has one purpose.
- **Track A decides** the number of words, the 10 and 60 minute limits, the permissions and what "reachable now" means. The mockups show examples.
- **"Keep both"** needs support in `core`. Today a transfer fails if a file with that name exists.
- `Work laptop`, `Tablet`, the terminal text, the fingerprints, the words and the other two services are invented examples.

## Changing the mockups

Edit the files in `src/`, then run:

```
node docs/apps/mockups/desktop/src/build.mjs
```

`shared.css` and `shared.js` hold what the three have in common. `d1`, `d2` and `d3` hold the layouts. The fonts are Cinzel and Courier Prime, both under the SIL Open Font License; the licences are in `src/fonts/`.
