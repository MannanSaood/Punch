// What the app core sends, exactly as in core/punch-app/src/model.rs. Change
// both together.

export type Peer = { id: string; name: string }
export type Risk = 'low' | 'medium' | 'high'
export type FileInfo = {
  /** Show it only through `visible()`. */
  name: string
  size: number
  risk: Risk
  about: string
  disguised: boolean
  /** Empty until the file was checked. */
  fingerprint: string
  /** This is a whole folder. `size` and `risk` are then about all of it. */
  folder?: FolderInfo | null
}
export type FolderInfo = {
  files: number
  /** Inside of it, on every level. */
  folders: number
  /** Paths of its riskiest files, if any has a risk. Only through `visible()`. */
  risky: string[]
  /** Links and special files in a folder to send. They stay here. */
  left_out: number
}
export type Picked = { id: string; file: FileInfo }
export type Protocol = 'tcp' | 'udp' | 'both'
export type Port = { port: number; protocol: Protocol; name: string; local_port: number | null }
export type SharedPort = { port: number; protocol: Protocol; name: string }
export type Permission = 'files' | 'clipboard' | 'ports' | 'chat' | 'find' | 'notifications' | 'tv' | 'phone' | 'media' | 'terminal' | 'control'
export type Target = { with: 'code' } | { with: 'device'; id: string }
export type SharePort = {
  port: number
  protocol: Protocol
  name?: string
  to: Target
  uses?: number
}
export type View = { permissions: Permission[]; ports: SharedPort[]; battery: Battery | null }
/** Only phones tell it, and only to devices that may find them. */
export type Battery = { percent: number; charging: boolean }
/** Text that another app shared. `link` is all of it, if it is one. Only through `visible()`. */
export type Offered = { id: string; bytes: number; lines: number; link: string | null }

export type Problem = { code: ProblemCode; message: string }
export type ProblemCode =
  | 'invalid_code' | 'wrong_code' | 'cancelled_code' | 'busy_code' | 'nobody_waiting'
  | 'other_left' | 'offline' | 'not_reachable' | 'not_allowed' | 'busy' | 'declined' | 'removed'
  | 'lost' | 'no_direct_path' | 'other_is_older' | 'other_is_newer' | 'needs_permission'
  | 'cannot_host' | 'too_late' | 'too_soon' | 'unknown' | 'other'

export type Kind =
  | 'open' | 'send' | 'receive' | 'share_port' | 'use_port' | 'chat' | 'send_clipboard' | 'receive_clipboard' | 'terminal'
  | 'hosted_terminal' | 'media' | 'pointer' | 'hosted_pointer' | 'phone' | 'hosted_phone' | 'tv' | 'pair'
  /** One code for several people, who send files here or get the same ones. Its `id` is the `group` of theirs. */
  | 'collect' | 'hand_out'
export type SessionState =
  /** `joining` is for a code for a group: whoever entered it types a name. */
  | { is: 'preparing' | 'calling' | 'joining' | 'asking' | 'trying' | 'running' }
  | { is: 'code'; code: string }
  | { is: 'question'; id: string }
  | { is: 'lost'; code: string }
  | { is: 'done' | 'stopped' | 'declined' }
  | { is: 'failed'; error: Problem }
export type Connection = 'direct' | 'relay'
export type End = 'exited' | 'left' | 'idle' | 'time_up' | 'stopped' | 'revoked' | 'failed'
export type Session = {
  id: string
  /** What was started with one tap has the same one, like the same files for several devices. */
  group: string | null
  kind: Kind
  peer: Peer | null
  /** Somebody who is not paired, with the name that they gave themselves. */
  guest: string | null
  /** The same ones are on the device of that person, unless somebody is in between. */
  words: string[]
  state: SessionState
  connection: Connection | null
  files: FileInfo[]
  progress: { done: number; total: number } | null
  saved: string[]
  port: Port | null
  streams: number
  /** How many bytes went through the port, both ways. */
  traffic: number
  end: End | null
  /** The other computer ignores the pointer, because Punch asks the person there something. */
  paused: boolean
  /** The phone can be used here, and not only seen. */
  touches: boolean
  /** The phone can also be typed on. */
  types: boolean
  since: string
  ended: string | null
  /** `relayOnce()` can try it again. Only then show a button for that. */
  can_relay: boolean
  /** Nobody was asked about these files. Say so. */
  unasked: boolean
}
/** A port of a paired device that a person kept, with a name of their own. */
export type SavedPort = { id: string; device: string; port: number; protocol: Protocol; name: string; local_port: number | null }
export type Message = { mine: boolean; text: string; time: string }

/** Open questions, only to say that there is one. Pages cannot answer them. */
export type Question = {
  id: string
  session: string | null
  peer: Peer | null
  ask: { kind: string }
  asked: string
  until: string
}
export type Overview = { sessions: Session[]; questions: Question[]; picked: Picked[]; offered: Offered | null; online: boolean }
export type AppEvent =
  | { type: 'session'; session: Session }
  | { type: 'session_removed'; id: string }
  | { type: 'question'; question: Question }
  | { type: 'question_closed'; id: string }
  | { type: 'message'; session: string; message: Message }
  | { type: 'watched'; text: string }
  | { type: 'picked'; files: Picked[]; problems: Problem[] }
  | { type: 'offered'; text: Offered | null }
  | { type: 'dragging'; over: boolean }
  | { type: 'devices' }
  | { type: 'settings' }
  | { type: 'reachable'; online: boolean }

export type Device = {
  id: string
  name: string
  platform: string
  paired_at: string
  permissions: Permission[]
  /** It can prove that a person is there before it gets a terminal. */
  has_unlock: boolean
  unattended_until: string | null
  /** Pictures and the like are saved without a question. */
  unasked_files: boolean
  /** What is copied there goes onto the clipboard here, and the other way round. */
  unasked_text: boolean
  /** It gets the notifications of this phone. */
  notified: boolean
  /** What it called itself when it was paired, if it has another name here. */
  called_itself: string | null
}
export type ThisDevice = {
  name: string
  hosting: boolean
  can_host: boolean
  /** Whether `clipboard` can be allowed here at all. */
  can_paste: boolean
  /** Whether `media` and `control` can be allowed here at all. */
  can_control: boolean
  /** It only shows the screens of others. */
  television: boolean
  /** The version for phones that can neither touch the screen nor read notifications. */
  basic: boolean
  administrator: boolean
  idle_minutes: number
  max_minutes: number
}
export type Desktop = {
  /** Whether Punch stays in the tray when its window closes. */
  tray: boolean
  autostart: boolean
  /** The shortcut that stops every terminal of this computer. */
  shortcut: Shortcut
  updates: Updates
  /** A version that was found, and is not installed. */
  newer: string | null
  /** The device that gets the clipboard with a shortcut, if that is on. */
  clipboard_to: string | null
  clipboard_shortcut: Shortcut
  /** Whether what is copied here can go to other devices by itself. */
  shares_copied: boolean
}
/** `off`: this Punch has no key to check them with. `by_hand`: something else installed it. */
export type Updates = 'off' | 'by_hand' | 'works'
/** How looking for one ended, if Punch still runs. */
export type Updated = { is: 'newest' | 'kept' } | { is: 'by_hand'; version: string }
/** `taken`: another program has it. `unsupported`: this desktop has none. */
export type Shortcut = 'works' | 'taken' | 'unsupported'
export type Service = { port: number; protocol: Protocol; name: string; program: string }
export type Settings = {
  server: string
  relay: string
  direct_only: boolean
  chat_log: boolean
  keep_history: boolean
  warn_mobile_data: boolean
  haptics: Haptics
  keep_running: boolean
  look_for_updates: boolean
  folder: string | null
  clipboard_to: string | null
  saved_ports: SavedPort[]
  /** Where received files go now. */
  saved_in: string
}
/** What of the app can be felt with a finger. Phones only. */
export type HapticPart = 'animations' | 'touchpad' | 'scrolling' | 'remote'
export type Haptics = Record<HapticPart, boolean>
export type Feel = 'soft' | 'press' | 'release' | 'hold' | 'tick' | 'done' | 'wrong'
export type Change = Partial<Omit<Settings, 'folder' | 'clipboard_to' | 'saved_ports' | 'saved_in'>>
export type Past = {
  kind: Kind
  /** Empty if a code was used. */
  device: string
  /** What somebody called themselves who came with a code for a group. */
  guest: string
  began: string
  ended: string
  outcome: 'done' | 'stopped' | 'declined' | 'failed'
  connection: Connection | null
  /** `folder` is how many files were in it, if it was one. */
  files: { name: string; size: number; folder?: number | null }[]
  port: number | null
  /** How many bytes went through that port. */
  traffic: number
  unattended: boolean
}
export type NetworkCheck = {
  outlook: 'good' | 'mixed' | 'poor' | 'blocked' | 'unknown'
  advice: string[]
  found: {
    online: boolean
    ipv4: boolean
    ipv6: boolean
    nat: string
    port_mapping: string
    vpn: boolean
  }
}

// ─── The page of a question ───

export type Sheet = {
  id: string
  title: string
  lines: string[]
  words: string[]
  choices: { text: string; detail: string; chosen: boolean; careful: boolean }[]
  /** Only shown after a click on "Details". */
  details: string[]
  warning: string | null
  yes: string
  no: string
  careful: boolean
}

// ─── The sign ───

export type Sign = { controls: { name: string; since: string }[]; shortcut: Shortcut }

// ─── The window that shows this computer on a TV ───

/** `through` is the paired device that passes everything on, if it is not in this network. */
export type Tv = { id: string; name: string; model: string; through: string | null }
export type TvCodec = 'h264' | 'vp8'
export type TvOffer = { codecs: TvCodec[]; sound: boolean; width: number; height: number; frames: number }
export type TvChosen = { codec: TvCodec; sound: boolean; width: number; height: number; frames: number }
export type TvNow = {
  /** Leave pictures out for now. */
  wait: boolean
  /** The next one has to be a whole one. */
  key: boolean
  bits: number
  end: 'stopped' | 'there' | 'lost' | null
}

// ─── The page of a terminal ───

export type FromTerminal = { is: 'output'; text: string } | { is: 'session'; session: Session }

// ─── The remote ───

export type MediaKey = 'play_pause' | 'next' | 'previous' | 'louder' | 'quieter' | 'mute'
export type Button = 'left' | 'right' | 'middle'
/** Keys that write nothing. */
export type Key =
  | 'enter' | 'backspace' | 'delete' | 'tab' | 'escape' | 'left' | 'right' | 'up' | 'down' | 'home' | 'end' | 'page_up' | 'page_down'
/** Something that a hand does. Only whole numbers. */
export type Action =
  | { do: 'media'; key: MediaKey }
  | { do: 'move' | 'scroll'; x: number; y: number }
  | { do: 'press' | 'release'; button: Button }
  | { do: 'key'; key: Key }
  | { do: 'type'; text: string }

/** Whether paired devices reach this phone while Punch is closed. */
export type Reach = {
  on: boolean
  /** Android may still pause Punch to save battery. */
  limited: boolean
}

/** What the system has at the top of the screen, in pixels of the page. */
export type Edges = {
  /** Where the status bar ends. */
  top: number
  /** The camera in the screen, by its middle. */
  hole: { x: number; y: number; size: number } | null
}

export type PhoneKey = 'back' | 'home' | 'recents' | 'enter' | 'backspace' | 'delete' | 'left' | 'right' | 'up' | 'down'
/** What the person at the computer does on a phone. From 0 at the left and the top to 65535. */
export type PhoneInput =
  | { do: 'touch'; phase: 'down' | 'move' | 'up'; x: number; y: number }
  | { do: 'key'; key: PhoneKey }
  | { do: 'type'; text: string }
