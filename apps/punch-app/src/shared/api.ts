// The only file that talks to Rust. Every function throws a `Problem`.

import { Channel, invoke as call } from '@tauri-apps/api/core'
import type * as T from './types.ts'

declare global {
  interface Window {
    /** Android only: shows Rust that this page is the one that is there now. */
    punchPage?: string
  }
}

const android = import.meta.env?.TAURI_ENV_PLATFORM === 'android'

async function invoke<R>(command: string, args?: Record<string, unknown>): Promise<R> {
  if (!android) return call<R>(command, args)
  while (!window.punchPage)
    await new Promise((done) => window.addEventListener('punch-page', done, { once: true }))
  return call<R>(command, args, { headers: { 'punch-page': window.punchPage } })
}

/** Hears everything from now on. The first call has all that is there already,
 * and later ones replace it if the page was too slow. */
export function listen(on: { overview: (all: T.Overview) => void; event: (it: T.AppEvent) => void }) {
  const channel = new Channel<{ overview: T.Overview } | { event: T.AppEvent }>()
  channel.onmessage = (it) => ('overview' in it ? on.overview(it.overview) : on.event(it.event))
  return invoke<void>('listen', { channel })
}

export const overview = () => invoke<T.Overview>('overview')

export const chooseFiles = () => invoke<T.Picked[]>('choose_files')
/** The same for a whole folder. Nothing if none was chosen. */
export const chooseWholeFolder = () => invoke<T.Picked[]>('choose_whole_folder')
export const unpick = (id: string) => invoke<void>('unpick', { id })
export const chooseFolder = () => invoke<boolean>('choose_folder')
export const showSaved = (session: string, index: number) =>
  invoke<void>('show_saved', { session, index })

/** Opens the share menu of the phone. Android only: elsewhere, use `copy`. */
export const shareCode = (id: string) => invoke<void>('share_code', { id })
/** Opens a port of another device in the browser, as http://localhost. */
export const openPort = (id: string) => invoke<void>('open_port', { id })
/** The code that was copied, on Android. Throws if there is none, because a page
 * gets nothing else from the clipboard. */
export const pasteCode = () => invoke<string>('paste_code')
/** Opens the camera of the phone and gives the code that it saw, or null if the
 * person closed it. Android only. A page gets nothing else that the camera sees. */
export const scanCode = () => invoke<string | null>('scan_code')
/** Android only: whether paired devices reach this phone while Punch is closed. */
export const reach = () => invoke<T.Reach>('reach')
/** Turning it on opens a question. Says whether it is on now. */
export const setReach = (on: boolean) => invoke<boolean>('set_reach', { on })
/** Android only: the list of apps that may use the battery freely. */
export const openBattery = () => invoke<void>('open_battery')
/** Where the top of the screen is, and lets the main page draw up to it. The
 * page has to keep its content below `top`. */
export const edges = () => invoke<T.Edges>('edges')
/** Phones only: lets the finger feel something, unless that is off. */
export const feel = (part: T.HapticPart, what: T.Feel) => invoke<void>('feel', { part, what })
export const isMetered = () => invoke<boolean>('is_metered')
/** Call it from a click. */
export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const area = document.createElement('textarea')
    area.value = text
    document.body.append(area)
    area.select()
    const done = document.execCommand('copy')
    area.remove()
    if (!done) throw { code: 'other', message: 'This could not be copied.' } satisfies T.Problem
  }
}

// These return the number of the new session at once. The rest arrives as events.
export const send = (files: string[], to: T.Target, copies = 1) =>
  invoke<string>('send', { files, to, copies })
/** To several paired devices at once. Each has a session of its own. This returns the `group` of them all. */
export const sendToAll = (files: string[], devices: string[]) => invoke<string>('send_to_all', { files, devices })
/** A code for several people, who send files here. This returns the `group` of theirs. */
export const collect = () => invoke<string>('collect')
/** A code for several people, who get these files. */
export const handOut = (files: string[]) => invoke<string>('hand_out', { files })
/** For a session that is `joining`. No files for whoever gets some. */
export const joinGroup = (id: string, name: string, files: string[]) => invoke<void>('join_group', { id, name, files })
export const retry = (id: string) => invoke<string>('retry', { id })
/** For a session with `can_relay`. Asks in a question of its own, and starts the
 * same again. Nothing if the person said no. "Direct only" stays on. */
export const relayOnce = (id: string) => invoke<string | null>('relay_once', { id })
export const openCode = (code: string) => invoke<string>('open_code', { code })
export const sharePort = (share: T.SharePort) => invoke<string>('share_port', { share })
export const usePort = (device: string, port: T.SharedPort, localPort: number | null = null) =>
  invoke<string>('use_port', { device, port, localPort })
/** Keeps the port that this session uses. Only for paired devices. The list is
 * in `settings().saved_ports`. */
export const savePort = (session: string, name: string) => invoke<void>('save_port', { id: session, name })
export const forgetPort = (id: string) => invoke<void>('forget_port', { id })
/** Opens it like the first time, so the other device decides again. */
export const openSaved = (id: string) => invoke<string>('open_saved', { id })
/** The text on the clipboard here, for the clipboard there. Call it from a click. */
export const sendClipboard = (device: string) => invoke<string>('send_clipboard', { device })
/** Computers only: which device gets it with the shortcut. Opens a question and
 * returns `false` if the answer was no. `null` turns the shortcut off at once. */
export const setClipboardKey = (device: string | null) => invoke<boolean>('set_clipboard_key', { device })
export const chat = (target: T.Target) => invoke<string>('chat', { with: target })
export const pair = () => invoke<string>('pair')

export const say = (id: string, text: string) => invoke<void>('say', { id, text })
export const messages = (id: string) => invoke<T.Message[]>('messages', { id })
/** Opens the page of the terminal. On Android it replaces this one. */
export const openTerminal = (device: string) => invoke<void>('open_terminal', { device })

/** Computers only: opens a window with the screen of a paired phone, which asks there. */
export const openPhone = (device: string) => invoke<void>('open_phone', { device })
/** Phones only: the settings of Android where Punch may be allowed to touch the screen. */
export const openFingers = () => invoke<void>('open_fingers')

/** Only for the window with the screen of a phone. */
export const phone = {
  /** `picture` gets what the phone shows, and with a 2 in front what it plays. */
  start(on: (it: T.Session) => void, picture: (it: ArrayBuffer) => void) {
    const [session, pictures] = [new Channel<T.Session>(), new Channel<ArrayBuffer>()]
    session.onmessage = on
    pictures.onmessage = picture
    return invoke<T.Peer>('phone_start', { session, pictures })
  },
  seen: () => invoke<void>('phone_seen'),
  whole: () => invoke<void>('phone_whole'),
  act: (input: T.PhoneInput) => invoke<void>('phone_act', { input }),
}

/** TVs here and near paired devices. Takes some seconds. */
export const findTvs = () => invoke<T.Tv[]>('find_tvs')
/** Phones only: shows this screen there, after a question here and one of Android. */
export const showOnTv = (id: string) => invoke<string>('show_on_tv', { id })

/** Computers only: opens the window that shows this one on a TV. */
export const openTv = () => invoke<void>('open_tv')
/** Only for that window. */
export const tv = {
  /** Takes some seconds, and ends whatever was shown. */
  find: () => invoke<T.Tv[]>('tv_find'),
  /** Whether it surely is a TV. If not, a person has to say that it is fine. */
  connect: (id: string) => invoke<boolean>('tv_connect', { id }),
  start: (offer: T.TvOffer, sure: boolean) => invoke<T.TvChosen>('tv_start', { offer, sure }),
  /** What `pack` made. Empty ones only ask how it goes. */
  add: (pieces: Uint8Array) => call<T.TvNow>('tv_add', pieces),
  stop: () => invoke<void>('tv_stop'),
}

/** Phones only: opens the page for the pointer of a computer, in place of this one. */
export const openPointer = (device: string) => invoke<void>('open_pointer', { device })
/** Starts to use the keys for media of a computer, without a question there. They
 * work once the session runs. */
export const openMedia = (device: string) => invoke<string>('open_media', { device })
export const pressMedia = (id: string, key: T.MediaKey) => invoke<void>('press_media', { id, key })

export const stop = (id: string) => invoke<void>('stop', { id })
export const stopAll = () => invoke<void>('stop_all')
export const stopTerminals = () => invoke<void>('stop_terminals')
export const dismiss = (id: string) => invoke<void>('dismiss', { id })
export const watched = () => invoke<string>('watched')

export const devices = () => invoke<T.Device[]>('devices')
export const online = () => invoke<string[]>('online')
export const look = (device: string) => invoke<T.View>('look', { device })
export const deny = (device: string, permission: T.Permission) =>
  invoke<void>('deny', { device, permission })
export const denyUnattended = (device: string) => invoke<void>('deny_unattended', { device })

// These ask the person first, outside this page. False if nothing was changed.
export const askPermissions = (device: string, wanted: T.Permission[] = []) =>
  invoke<boolean>('ask_permissions', { device, wanted })
/** Opens a question. Then pictures, sound, video and plain text of that device
 * are saved without asking, up to a limit for each day. */
export const askUnaskedFiles = (device: string) => invoke<boolean>('ask_unasked_files', { device })
export const denyUnaskedFiles = (device: string) => invoke<void>('deny_unasked_files', { device })
/** Opens a question. Then what is copied on one of the two goes to the other,
 * once it is turned on there too. */
export const askSharedClipboard = (device: string) => invoke<boolean>('ask_shared_clipboard', { device })
export const denySharedClipboard = (device: string) => invoke<void>('deny_shared_clipboard', { device })
/** Android only. Opens a question. Then that computer gets the notifications of
 * this phone, once it is turned on there and Android allows it. */
export const askNotifications = (device: string) => invoke<boolean>('ask_notifications', { device })
export const denyNotifications = (device: string) => invoke<void>('deny_notifications', { device })
/** Whether Android lets Punch read notifications. */
export const mayReadNotifications = () => invoke<boolean>('may_read_notifications')
/** Opens the switch for that in the settings of Android. */
export const openNotifications = () => invoke<void>('open_notifications')
/** A phone only sees what was copied while Punch is in front. */
/** Makes a phone ring that allows it. */
export const ring = (device: string) => invoke<void>('ring', { device })
/** Text that another app shared. */
export const sendOffered = (id: string, device: string) => invoke<string>('send_offered', { id, device })
export const forgetOffered = (id: string) => invoke<void>('forget_offered', { id })
export const shareCopied = () => invoke<void>('share_copied')
export const askUnattended = (device: string, hours: number) =>
  invoke<boolean>('ask_unattended', { device, hours })
export const askHosting = () => invoke<boolean>('ask_hosting')
export const askRemove = (device: string) => invoke<boolean>('ask_remove', { device })
export const askClearHistory = () => invoke<boolean>('ask_clear_history')

export const thisDevice = () => invoke<T.ThisDevice>('this_device')
export const renameDevice = (device: string, name: string) => invoke<void>('rename_device', { device, name })
export const setName = (name: string) => invoke<void>('set_name', { name })
/** Asks first if they can stay open longer than before. False if nothing was changed. */
export const setTerminalLimits = (idleMinutes: number, maxMinutes: number) =>
  invoke<boolean>('set_terminal_limits', { idleMinutes, maxMinutes })
export const stopHosting = () => invoke<void>('stop_hosting')
export const services = () => invoke<T.Service[]>('services')
export const history = () => invoke<T.Past[]>('history')
export const checkNetwork = () => invoke<T.NetworkCheck>('check_network')
export const settings = () => invoke<T.Settings>('settings')
/** Asks first about another server or relay, and before relays are used again.
 * False if nothing was changed. */
export const changeSettings = (change: T.Change) => invoke<boolean>('change_settings', { change })

/** Desktop only: what belongs to the computer and not to Punch. */
export const desktop = () => invoke<T.Desktop>('desktop')
export const setAutostart = (on: boolean) => invoke<void>('set_autostart', { on })
/** Looks for a new version. If there is one, Rust asks, installs it and starts Punch again. */
export const update = () => invoke<T.Updated>('update')

/** Only for the page of a question. */
export const question = {
  read: () => invoke<T.Sheet>('question'),
  answer: (yes: boolean, chosen: number[]) => invoke<void>('answer', { reply: { yes, chosen } }),
}

/** Only for the sign that shows while somebody controls this computer. */
export const sign = {
  /** `height` is what the text needs, in pixels of the page. */
  read: (height: number) => invoke<T.Sign>('sign_read', { height }),
  open: () => invoke<void>('sign_open'),
  stop: () => invoke<void>('sign_stop'),
}

let typed: Promise<unknown> = Promise.resolve()

/** Only for the page of a terminal. */
export const terminal = {
  // Shows Rust that this is the page that was opened for this terminal.
  ticket: globalThis.location?.search.slice(1) ?? '',
  start(columns: number, rows: number, on: (it: T.FromTerminal) => void) {
    const channel = new Channel<T.FromTerminal>()
    channel.onmessage = on
    return invoke<T.Peer>('terminal_start', { ticket: this.ticket, columns, rows, channel })
  },
  /** One call after the other: two at once may reach Rust in any order, and then
   * letters change places. */
  type(keys: string) {
    const it = typed.then(() => invoke<void>('terminal_type', { ticket: terminal.ticket, keys }))
    typed = it.catch(() => {})
    return it
  },
  resize: (columns: number, rows: number) =>
    invoke<void>('terminal_resize', { ticket: terminal.ticket, columns, rows }),
  shown: (bytes: number) => invoke<void>('terminal_shown', { ticket: terminal.ticket, bytes }),
  close: () => invoke<void>('terminal_close'),
  /** Like `relayOnce`. Tells the page that has to replace this one. */
  relay: () => invoke<string | null>('terminal_relay', { ticket: terminal.ticket }),
}

/** Only for the page of a pointer. */
export const pointer = {
  // Like that of a terminal.
  ticket: terminal.ticket,
  start(on: (it: T.Session) => void) {
    const channel = new Channel<T.Session>()
    channel.onmessage = on
    return invoke<T.Peer>('pointer_start', { ticket: this.ticket, channel })
  },
  act: (action: T.Action) => invoke<void>('pointer_act', { ticket: pointer.ticket, action }),
  feel: (part: T.HapticPart, what: T.Feel) => invoke<void>('pointer_feel', { part, what }),
  close: () => invoke<void>('pointer_close'),
  relay: () => invoke<string | null>('pointer_relay', { ticket: pointer.ticket }),
}

/** Whatever was thrown, as something to show. */
export function problem(error: unknown): T.Problem {
  if (typeof error === 'object' && error && 'code' in error && 'message' in error)
    return error as T.Problem
  return { code: 'other', message: String(error) }
}
