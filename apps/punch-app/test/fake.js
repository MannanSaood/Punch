// Takes the place of Rust in a web view, so that screens can be looked at
// without a phone. `phone-screens.ts` puts it in front of the scripts of the app.
// Nothing of this is part of the app.
;(() => {
  // Like `freezePrototype` in `tauri.conf.json`. Some libraries break with it.
  Object.freeze(Object.prototype)
  const scene = window.fakeScene
  const day = (ago, time) => new Date(Date.parse(`2026-06-15T${time}:00`) - ago * 86_400_000).toISOString()
  const file = (name, size, risk = 'low', about = '') => ({ name, size, risk, about, disguised: false, fingerprint: 'c3ab8ff13720e8ad9047dd39466b3c8974e592c2fa383d4a3960714caef0c4f2' })
  const session = (it) => ({
    id: 's', group: null, guest: null, words: [], kind: 'receive', peer: { id: 'pc', name: 'Studio PC' }, state: { is: 'running' }, connection: 'direct',
    files: [file('Holiday photos from the summer in the mountains.zip', 48_200_000)], progress: { done: 20_100_000, total: 48_200_000 },
    saved: [], port: null, streams: 0, traffic: 0, can_relay: false, unasked: false, paused: false, touches: false, types: false, end: null, since: day(0, '10:00'), ended: null, ...it,
  })
  const devices = [
    { id: 'pc', name: 'Studio PC', platform: 'windows', paired_at: day(3, '10:00'), permissions: ['files', 'ports'], has_unlock: false, unattended_until: null, unasked_files: false, unasked_text: false, notified: false, called_itself: null },
    { id: 'phone', name: 'A tablet with a name that is far too long for one line \u202Egpj.exe', platform: 'android', paired_at: day(9, '10:00'), permissions: [], has_unlock: true, unattended_until: null, unasked_files: false, unasked_text: false, notified: false, called_itself: null },
  ]
  const past = (it) => ({ kind: 'send', device: 'Studio PC', guest: '', began: day(0, '09:58'), ended: day(0, '10:00'), outcome: 'done', connection: 'direct', files: [{ name: 'report.pdf', size: 1_400_000 }], port: null, traffic: 0, unattended: false, ...it })
  const answers = {
    devices,
    online: ['pc'],
    look: { permissions: ['files', 'chat', 'media', 'terminal', 'control'], ports: [{ port: 3000, protocol: 'tcp', name: 'Web server' }, { port: 5432, protocol: 'tcp', name: '' }] },
    settings: { server: 'wss://punch.example.org', relay: '', direct_only: false, chat_log: false, keep_history: true, warn_mobile_data: true, haptics: { animations: true, touchpad: true, scrolling: true, remote: true }, keep_running: false, look_for_updates: false, folder: null, clipboard_to: null, saved_ports: [], saved_in: 'Downloads/Punch' },
    this_device: { name: 'Pixel 6', hosting: false, can_host: false, can_paste: true, can_control: false, television: false, basic: false, administrator: false, idle_minutes: 15, max_minutes: 120 },
    history: [past(), past({ kind: 'receive', device: '', connection: 'relay', files: [{ name: 'a.iso', size: 4e9 }, { name: 'b', size: 2 }] }), past({ kind: 'terminal', files: [], began: day(1, '08:00'), ended: day(1, '09:10') }), past({ kind: 'use_port', port: 3000, files: [], ended: day(5, '10:00'), outcome: 'failed' })],
    check_network: { outlook: 'mixed', advice: ['Turn on UPnP in the settings of your router.'], found: { online: true, ipv4: true, ipv6: false, nat: 'hard', port_mapping: 'unavailable', vpn: true } },
    choose_files: [], choose_whole_folder: [{ id: 'f', file: { ...file('Summer in the mountains', 2_400_000_000), folder: { files: 312, folders: 14, risky: [], left_out: 2 } } }], messages: [], is_metered: false, edges: { top: 0, hole: null }, paste_code: '7421-K7M-Q2X', scan_code: '7421-K7M-Q2X', reach: { on: false, limited: true }, set_reach: true, open_code: 's', send: 's', send_to_all: 'g', collect: 'g', hand_out: 'g', pair: 's', chat: 's', share_port: 's', use_port: 's', send_clipboard: 's',
    ask_permissions: true, ask_notifications: true, may_read_notifications: false, change_settings: true, ask_remove: true, ask_clear_history: true,
    terminal_start: { id: 'pc', name: 'Studio PC' }, pointer_start: { id: 'pc', name: 'Studio PC' }, open_media: 'm', find_tvs: [], show_on_tv: 's',
  }
  const made = scene.make ? new Function('session', 'file', 'devices', 'past', `return ${scene.make}`)(session, file, devices, past) : {}
  Object.assign(answers, made.answers)
  if (made.saved) answers.settings.saved_ports = made.saved
  if (made.only) answers.settings.direct_only = true
  answers.open_saved = 's'
  const callbacks = new Map()
  const called = (window.fakeCalls = [])
  let next = 1
  let main
  const sender = (channel) => {
    let index = 0
    return (message) => callbacks.get(channel.id)({ index: index++, message })
  }
  window.fakeEvent = (event) => main({ event })
  window.fakeDevices = (change) => {
    answers.devices = answers.devices.map((it) => ({ ...it, ...change }))
    main({ event: { type: 'devices' } })
  }
  window.fakeSession = (it) => main({ event: { type: 'session', session: session(it) } })
  window.punchPage = 'fake'
  if (scene.screen && !history.state) history.replaceState({ screen: scene.screen, depth: 1 }, '')
  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      callbacks.set(next, callback)
      return next++
    },
    unregisterCallback: (id) => callbacks.delete(id),
    async invoke(command, args) {
      called.push([command, JSON.parse(JSON.stringify({ ...args, channel: undefined }))])
      if (command === 'listen') {
        main = sender(args.channel)
        main({ overview: { sessions: made.sessions ?? [], questions: [], picked: made.picked ?? [], offered: made.offered ?? null, online: true } })
        return
      }
      if (command === 'terminal_start') {
        const send = sender(args.channel)
        window.fakeOutput = (text) => send({ is: 'output', text })
        window.fakeState = (it) => send({ is: 'session', session: session({ kind: 'terminal', files: [], progress: null, ...it }) })
        window.fakeState(made.terminal ?? {})
        if (!made.terminal) window.fakeOutput('C:\\Users\\studio> dir\r\n 12 files\r\nC:\\Users\\studio> ')
      }
      if (command === 'pointer_start') {
        const send = sender(args.channel)
        window.fakeState = (it) => send(session({ kind: 'pointer', files: [], progress: null, ...it }))
        window.fakeState(made.pointer ?? {})
      }
      // Rust gets calls that are made at once in any order.
      if (command === 'terminal_type' && called.filter((it) => it[0] === command).length === 1) await new Promise((done) => (made.hold ? (window.fakeGo = done) : setTimeout(done, 50)))
      const answer = answers[command]
      if (command === 'set_reach') answers.reach.on = args.on && answer
      if (answer?.throw) throw answer.throw
      if (answer?.never) return new Promise(() => {})
      const kept = answers.settings
      if (command === 'change_settings' && answer) Object.assign(kept, args.change)
      if (command === 'save_port') kept.saved_ports = [{ id: '3000-pc', device: 'pc', port: 3000, protocol: 'tcp', name: args.name, local_port: 3000 }]
      if (command === 'forget_port') kept.saved_ports = kept.saved_ports.filter((it) => it.id !== args.id)
      return structuredClone(answer)
    },
  }
})()
