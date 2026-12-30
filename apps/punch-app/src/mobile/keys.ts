// The keys of a terminal that keyboards on phones do not have.

export type Key = { name: string; label?: string; icon?: 'up' | 'down' | 'left' | 'right' } & (
  | { keys: string; arrow?: undefined; held?: undefined }
  | { arrow: string; keys?: undefined; held?: undefined }
  | { held: 'ctrl' | 'alt'; keys?: undefined; arrow?: undefined }
)

/** Two rows of seven, like in the approved design. */
export const KEYS: Key[] = [
  { name: 'ESC', label: 'Escape', keys: '\x1b' },
  { name: '/', label: 'Slash', keys: '/' },
  { name: '-', label: 'Dash', keys: '-' },
  { name: 'HOME', label: 'Home', arrow: 'H' },
  { name: 'up', label: 'Up', icon: 'up', arrow: 'A' },
  { name: 'END', label: 'End', arrow: 'F' },
  { name: 'PGUP', label: 'Page up', keys: '\x1b[5~' },
  { name: 'TAB', label: 'Tab', keys: '\t' },
  { name: 'CTRL', label: 'Control', held: 'ctrl' },
  { name: 'ALT', label: 'Alt', held: 'alt' },
  { name: 'left', label: 'Left', icon: 'left', arrow: 'D' },
  { name: 'down', label: 'Down', icon: 'down', arrow: 'B' },
  { name: 'right', label: 'Right', icon: 'right', arrow: 'C' },
  { name: 'PGDN', label: 'Page down', keys: '\x1b[6~' },
]

/** What a keyboard on the screen did to the text in the hidden field, as keys.
 * Such a keyboard changes whole words, long after they were typed. */
export function changed(before: string, after: string): string {
  const [old, now] = [[...before], [...after]]
  let same = 0
  while (same < old.length && same < now.length && old[same] === now[same]) same++
  return '\x7f'.repeat(old.length - same) + now.slice(same).join('').replaceAll('\n', '\r')
}

/** What the terminal says by itself when a program asks where the cursor is or
 * what it is running in. Nobody typed that. */
export const isReply = (keys: string) => /^\x1b\[(?:[?>]?[\d;]*[cnR]|\?[\d;]*\$y|[IO])$/.test(keys)

export type Held = { ctrl: boolean; alt: boolean }

/** What a tap on a key sends. Programs that fill the screen want other arrows. */
export function tapped(key: Key, application: boolean, held: Held): string {
  if (key.arrow) {
    const with_ = 1 + (held.alt ? 2 : 0) + (held.ctrl ? 4 : 0)
    if (with_ > 1) return `\x1b[1;${with_}${key.arrow}`
    return application ? `\x1bO${key.arrow}` : `\x1b[${key.arrow}`
  }
  return key.keys ? combined(key.keys, held) : ''
}

/** What was typed, with Ctrl and Alt from the row of keys. */
export function combined(typed: string, held: Held): string {
  let keys = typed
  // Only one character: pasted text is not meant for Ctrl.
  if (held.ctrl && keys.length === 1) {
    const code = keys.toUpperCase().charCodeAt(0)
    if (code >= 0x40 && code <= 0x5f) keys = String.fromCharCode(code & 0x1f)
    else if (keys === ' ' || keys === '2') keys = '\0'
    else if (keys === '?') keys = '\x7f'
    // Terminals agree on this one: Ctrl and / undo in many programs.
    else if (keys === '/' || keys === '-') keys = '\x1f'
  }
  return held.alt && keys.length === 1 ? `\x1b${keys}` : keys
}
