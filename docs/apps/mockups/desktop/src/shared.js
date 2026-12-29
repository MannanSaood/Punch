'use strict'
// Everything shown here is example data. Nothing is sent and no connection is made.
const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)]
const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c])
const svg = (d, x = '') => `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true" ${x}>${d}</svg>`
const I = {
  logo: '<svg viewBox="0 0 64 64" fill="currentColor" aria-hidden="true"><path fill-rule="evenodd" d="M23 0h18v18.6a16 16 0 0 0-18 0zM23 64h18V45.4a16 16 0 0 1-18 0z"/><path d="M12 29.25h40v5.5H12z"/><circle cx="12" cy="32" r="7"/><circle cx="52" cy="32" r="7"/></svg>',
  home: svg('<path d="M3 9l7-6 7 6v8H3z"/>'), send: svg('<path d="M10 14V3M5.5 7.5L10 3l4.5 4.5M3 17h14"/>'), recv: svg('<path d="M10 3v11M5.5 9.5L10 14l4.5-4.5M3 17h14"/>'),
  devices: svg('<path d="M2 4h11v8H2zM5 16h5M14.5 8H18v8h-3.5z"/>'), phone: svg('<path d="M6 2h8v16H6zM9 15.5h2"/>'), server: svg('<path d="M3 3h14v6H3zM3 11h14v6H3zM6 6h.5M6 14h.5"/>'), laptop: svg('<path d="M4 4h12v9H4zM2 16h16"/>'),
  port: svg('<path d="M7 2v5M13 2v5M4.5 7h11v3.5a5.5 5.5 0 0 1-11 0zM10 16v3"/>'), term: svg('<path d="M2 3h16v14H2zM5 7l3 3-3 3M10 13h5"/>'), chat: svg('<path d="M3 3h14v10H9l-4 4v-4H3z"/>'),
  hist: svg('<path d="M10 5v5l3.5 2"/><circle cx="10" cy="10" r="7.5"/>'), set: svg('<path d="M2 6h9M15 6h3M2 14h3M9 14h9M13 4v4M7 12v4"/>'), code: svg('<path d="M7 3L5 17M15 3l-2 14M3 7h14M3 13h14"/>'),
  x: svg('<path d="M4 4l12 12M16 4L4 16"/>'), min: svg('<path d="M4 10h12"/>'), max: svg('<path d="M4 4h12v12H4z"/>'), ok: svg('<path d="M3 10.5l5 5L17 5"/>'), warn: svg('<path d="M10 2.5L18.5 17h-17zM10 8v4.5M10 14v1.5"/>'), stop: svg('<path d="M5 5h10v10H5z"/>'),
  plus: svg('<path d="M10 3v14M3 10h14"/>'), next: svg('<path d="M8 4l6 6-6 6"/>'), back: svg('<path d="M12 4l-6 6 6 6"/>'), file: svg('<path d="M4 2h8l4 4v12H4zM12 2v4h4"/>'), off: svg('<path d="M3 3l14 14M4 9a9 9 0 0 1 3-2M10 6a9 9 0 0 1 6 3M7 12.5a4 4 0 0 1 5 0M10 16v.5"/>'), pin: svg('<path d="M3 5h14v11H3zM3 8h14"/>'), panel: svg('<path d="M2 3h16v14H2zM13 3v14"/>'),
}
const CODE = '7421-K7M-Q2X', ME = 'Studio PC'
const FILES = {
  invoice: { n: 'invoice.pdf', s: 2.4, k: 'PDF document', p: 'b7d5-0feb-4434' },
  setup: { n: 'setup.exe', s: 42, k: 'Windows program', p: '51ce-90a2-7f38' },
  tricky: { n: 'invoice\u202Efdp.exe', s: 1.1, k: 'Windows program', p: '0c44-e1b9-83d6' },
}
const HIGH = /\.(exe|bat|cmd|com|msi|dll|so|dylib|sh|bash|zsh|fish|ps1|app|dmg|pkg|deb|rpm|vbs|js|scr|reg|inf|py|lnk|hta|html?|iso|docm|xlsm|desktop|appimage|apk)$/i
const HID = /[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/
const riskOf = f => HID.test(f.n) ? ['high', 'The name contains a hidden character that changes how it reads. The real ending is <b>' + esc(f.n.slice(f.n.lastIndexOf('.'))) + '</b>.']
  : HIGH.test(f.n) ? ['high', 'This is a program. If you open it, it can do anything you can do on this computer.']
  : !/\.\w+$/.test(f.n) ? ['high', 'This file has no ending, so Punch cannot tell what it is.']
  : ['low', 'This type does not run by itself. Open it only if you expected it.']
// Hidden and right-to-left characters become visible marks; the ending is always shown in bold.
const showName = n => { const i = n.lastIndexOf('.'), m = s => [...s].map(c => HID.test(c) ? `<span class="mark">U+${c.codePointAt(0).toString(16).toUpperCase().padStart(4, '0')}</span>` : esc(c)).join(''); return `<span class="name" dir="ltr">${i > 0 ? m(n.slice(0, i)) + '<b>' + m(n.slice(i)) + '</b>' : m(n)}</span>` }
const mb = s => s >= 1000 ? (s / 1000).toFixed(1) + ' GB' : s >= 10 ? Math.round(s) + ' MB' : s.toFixed(1) + ' MB'
const PATHS = { direct: 'Direct', trying: 'Trying a direct connection', relay: 'Through a relay (encrypted)' }
const mini = m => `<svg viewBox="0 0 40 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><circle cx="4" cy="8" r="2.5" fill="currentColor"/><circle cx="36" cy="8" r="2.5" fill="currentColor"/>${m === 'direct' ? '<path d="M4 8h32M20 0v4.5M20 11.5V16"/>' : m === 'relay' ? '<path d="M20 5v11M4 8l12-6h8l12 6"/>' : '<path d="M4 8h11M25 8h11" stroke-dasharray="3 2"/><path d="M20 0v16"/>'}</svg>`
const pathWord = m => `<span class="pw">${mini(m)}<span>${PATHS[m]}</span></span>`
const WHY = { direct: 'Nothing in between. Each device can see the other\'s IP address.', trying: 'Nothing is sent yet. Punch gives this a few seconds first.', relay: 'Your network blocks direct connections. Still trying.' }
// The logo as a live drawing: a line between two devices, and the wall it has to get through.
const pathDraw = (m, a, b) => `<div class="path" role="group" aria-label="Connection between ${esc(a)} and ${esc(b)}: ${PATHS[m]}"><span class="name">${esc(a)}</span><svg viewBox="0 0 256 80" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><circle cx="9" cy="44" r="7" fill="currentColor" stroke="none"/><circle cx="247" cy="44" r="7" fill="currentColor" stroke="none"/>${m === 'direct' ? '<path d="M122 4h12v24a18 18 0 0 0-12 0zM122 80h12V60a18 18 0 0 1-12 0z" fill="currentColor" stroke="none"/><path d="M9 44h238" stroke-width="4"/>'
  : m === 'relay' ? '<path d="M122 26h12v54h-12z" fill="currentColor" stroke="none"/><path d="M9 44C50 44 70 12 118 12h20c48 0 68 32 109 32"/><path d="M120 5h16v14h-16z" fill="#080808"/>'
  : '<path d="M122 4h12v76h-12z" fill="currentColor" stroke="none"/><path d="M9 44h104M247 44H143" stroke-dasharray="10 7"/>'}</svg><span class="name">${esc(b)}</span><span class="cap">${PATHS[m]}</span><span class="why">${WHY[m]}${m === 'relay' ? ' <button class="lk note" data-act="go" data-arg="network">Check this network</button>' : ''}</span></div>`

const PERMS = [
  ['files', 'Can send files to this computer', 'You are still asked about every file.'],
  ['ports', 'Can open ports you share with it', 'Only the ones you pick, only while you share them.'],
  ['chat', 'Can start a chat with you', 'Messages are shown as plain text.'],
  ['shell', 'Can open a terminal on this computer', 'Full control of your account. You are asked every time.'],
]
const SERVICES = [
  { id: 'jelly', name: 'Jellyfin', port: 8096, prog: 'jellyfin.exe' },
  { id: 'vite', name: 'Vite dev server', port: 5173, prog: 'node.exe' },
  { id: 'pg', name: 'PostgreSQL', port: 5432, prog: 'postgres.exe' },
]
const HIST = [
  ['Today 14:20', 'files', 'invoice.pdf', 'Sent to Pixel', 'direct', 'Done, 2.4 MB'],
  ['Today 11:02', 'term', 'Terminal', 'On Home server', 'direct', 'You ended it, 12 min'],
  ['Yesterday 19:48', 'port', 'Port 8096, Jellyfin', 'Shared with Pixel', 'relay', 'Stopped, 1 h 40 min'],
  ['Yesterday 09:15', 'files', 'setup.exe', 'From someone with your code', 'direct', 'Declined, high risk'],
  ['27 Dec 16:30', 'chat', 'Chat', 'With Pixel', 'direct', 'Ended, 8 min'],
]
const KIND = { files: 'File', port: 'Port', chat: 'Chat', term: 'Terminal' }
let S, L, token = 0, pathPick = 'direct'
const kill = () => S.os === 'mac' ? '⌃⌥K' : 'Ctrl+Alt+K'
const mod = k => S.os === 'mac' ? '⌘' + k : 'Ctrl+' + k
const reset = () => ({
  page: 'home', dev: null, os: S?.os || 'win', size: S?.size || 'normal', text: S?.text || 100, calm: S?.calm || false, path: pathPick,
  online: true, view: 'normal', flow: null, ask: null, menu: null, drag: false, toast: '', hidden: false, sess: [], fil: 'all', q: '', page0: null,
  devs: {
    pixel: { id: 'pixel', name: 'Pixel', kind: 'phone', sys: 'Android phone', near: true, ver: '12 December 2026', perm: { files: true, ports: true, chat: true, shell: false }, there: 'You can send it files, share ports and chat. A phone never hosts a terminal.' },
    home: { id: 'home', name: 'Home server', kind: 'server', sys: 'Linux', near: true, ver: '3 December 2026', perm: { files: true, ports: false, chat: false, shell: false }, there: 'You can send it files, use its ports and ask for a terminal. It approves every session.', term: true },
    work: { id: 'work', name: 'Work laptop', kind: 'laptop', sys: 'macOS', near: false, pend: true, perm: {} },
  },
  chats: { pixel: [['14:02', 0, 'Did the invoice go out?'], ['14:03', 1, 'Sending it now.']], home: [], code: [] },
  term: [], tstep: 'pick', tz: 1,
  set: { login: false, tray: true, direct: false, chatlog: false, shell: false, wait: true }, hist: true,
})
// Names, codes and addresses keep their exact letters, so inside a Cinzel title they stay in Courier Prime.
const nm = t => `<span class="dn">${esc(t)}</span>`
const dn = id => id && S.devs[id] ? S.devs[id].name : 'Someone with your code'
const later = (ms, fn) => { const t = token; setTimeout(() => { if (t === token && !S.freeze) { fn(); render() } }, ms) }
const say = t => { $('#live').textContent = ''; setTimeout(() => { $('#live').textContent = t }, 30) }
const toast = t => { S.toast = t; say(t); const k = toast.k = {}; setTimeout(() => { if (toast.k === k) { S.toast = ''; render() } }, 4000) }
const btn = (label, act, arg = '', cls = '', x = '') => `<button class="b ${cls}" data-act="${act}" data-arg="${arg}" ${x}>${label}</button>`
const AF = 'data-af '
const H = (t, x = '') => `<${L.h} class="t" tabindex="-1" id="title" ${x}>${t}</${L.h}>`
const needNet = () => S.online ? '' : 'aria-disabled="true" data-why="You are offline. New codes need Punch\'s server."'

/* ───────── Parts ───────── */
const fileRow = (f, i, rm) => { const [r] = riskOf(f); return `<div class="row">${I.file}<div class="g">${showName(f.n)}<span class="note">${mb(f.s)}, ${esc(f.k)}${r === 'high' ? ', <span class="warnw">high risk</span>' : ''}</span></div>${rm ? `<button class="ic" data-act="rmfile" data-arg="${i}" aria-label="Remove ${esc(f.n)}">${I.x}</button>` : ''}</div>` }
const pick = (sel, codeLabel, codeNote, need) => `<div class="rows" role="radiogroup" aria-labelledby="whol">${[['code', codeLabel, codeNote, 'code'], ...Object.values(S.devs).filter(d => !d.pend).map(d => [d.id, d.name, d.near ? d.sys + ', reachable now' : d.sys + ', not reachable now', d.kind])].map(([id, n, t, ic]) => `<label class="row"><input type="radio" name="who" value="${id}" data-act="to" data-arg="${id}" ${sel === id ? 'checked' : ''}><span class="i">${I[ic]}</span><span class="g"><span>${esc(n)}</span><span class="note">${t}</span></span></label>`).join('')}</div>`
const bar = (id, label) => `<div class="pb" role="progressbar" aria-label="${label}" aria-valuemin="0" aria-valuemax="100" data-bar="${id}"><i></i></div>`
const codeBox = (what, foot = '') => `<div class="codebox solid"><p>${what}</p><p class="bigcode" aria-label="Code ${CODE.split('').join(' ')}">${CODE}</p><p class="note">Works once. It stops working when you cancel.</p><div class="btns">${btn('Copy', 'copy', '', 'main', AF)}${btn('Share', 'share')}${btn('Cancel', 'cancel')}</div></div>${foot}`

const sendView = () => {
  const f = S.flow, to = f.to, dev = S.devs[to], who = dev ? dev.name : 'the other device', tot = f.files.reduce((a, x) => a + x.s, 0), names = f.files.length > 1 ? f.files.length + ' files' : esc(f.files[0]?.n || '')
  if (f.step === 'compose') return `${H('Send files')}
    <div class="stack tight"><div class="rows">${f.files.map((x, i) => fileRow(x, i, true)).join('') || '<p class="row">No file chosen yet.</p>'}</div><div>${btn(I.plus + 'Add files', 'addfile', '', '', f.files.length ? '' : AF)}</div></div>
    ${f.fixed ? `<p>Goes to <b>${esc(dev ? dev.name : 'anyone with the code')}</b>.</p>` : `<div class="stack tight"><p class="lab" id="whol">Who gets them?</p>${pick(to, 'Anyone with a code', 'Makes a code that works once')}</div>`}
    <div class="btns">${btn(dev ? 'Send' : 'Make a code', 'make', '', 'main', (f.files.length ? AF : 'aria-disabled="true" data-why="Choose a file first."') + needNet())}${btn('Cancel', 'cancel')}</div>`
  if (f.step === 'checking') return `${H('Checking the file')}<p class="lead">Punch reads all of ${names} first, so the other side can check that it arrived unchanged. Large files take a while.</p>${bar('flow', 'Checking the file')}<p class="note"><span data-t="flowpct"></span> of ${mb(tot)}</p><div>${btn('Cancel', 'cancel', '', '', AF)}</div>`
  if (f.step === 'code') return `${H('Give them this code')}${codeBox(`For receiving <b>${names}</b>, ${mb(tot)}.`, `<p role="status">Waiting for the other device</p><dl class="kv"><dt>File fingerprint</dt><dd>${f.files.map(x => x.p || 'example').join('<br>')}<br><span class="note">The receiver should see the same.</span></dd><dt>In a terminal</dt><dd class="name">punch receive ${CODE}</dd></dl>`)}`
  if (f.step === 'asking') return `${H(`Waiting for ${dev ? nm(who) : esc(who)}`)}<p class="lead" role="status">${esc(who)} has been asked to accept <b>${names}</b>, ${mb(tot)}.</p><div>${btn('Cancel', 'cancel', '', '', AF)}</div>`
  if (f.step === 'lost') return lostView()
  if (f.step === 'done') return `${H('Sent')}<p class="lead"><b>${names}</b> arrived on ${esc(who)} unchanged.</p><div class="btns">${btn('Done', 'cancel', '', 'main', AF)}${btn('Send more', 'send')}</div>`
  return moveView(`Sending ${f.files.length > 1 ? names : nm(f.files[0]?.n || '')}`, ME, dev ? dev.name : 'Other device')
}
const lostView = () => `${H('The connection was lost')}<p class="lead">Nothing is lost: 1.1 of 2.4 MB arrived and is kept. The code still works. Try again on the other device.</p><p class="bigcode solid">${CODE}</p><div class="btns">${btn('Copy', 'copy', '', 'main', AF)}${btn('Cancel', 'cancel')}</div>`
const moveView = (title, a, b) => { const f = S.flow, m = f.step === 'trying' ? 'trying' : S.path; return `${H(title)}${pathDraw(m, a, b)}${f.step === 'trying' ? `<div>${btn('Cancel', 'cancel', '', '', AF)}</div>` : `<div class="stack tight">${bar('flow', 'Progress')}<p><span data-t="flowmb"></span> <span class="note" data-t="flowrate"></span></p></div><p class="note">You can leave this screen. It keeps running and stays under Active now.</p><div>${btn(I.stop + 'Stop', 'stopflow', '', '', AF)}</div>`}` }

const ERR = {
  wrong: ['That code is not correct', 'Check the letters and try again. After five wrong tries the code is cancelled.', 'Try again'],
  cancelled: ['This code was cancelled', 'It was tried too often with wrong letters. Nothing was sent. Ask the other person for a new code.', 'Enter a new code'],
  busy: ['Another device is using this code', 'Only one device can use it at a time. Try again shortly.', 'Try again'],
  nohost: ['Nobody is waiting on this code', 'It was mistyped, already used, or not started yet. Check it, or ask for a new one.', 'Try again'],
  left: ['The other device left', 'Nothing was saved. Ask the other person to start again, then use their new code.', 'Enter a new code'],
}
const codeForm = (big = true) => `<form data-form="receive" class="stack tight"><div class="fld"><label for="code">Code</label><input class="in code" id="code" autocomplete="off" spellcheck="false" maxlength="14" placeholder="0000-XXX-XXX" aria-describedby="codeh" ${S.flow?.kind === 'receive' ? AF : ''}><p class="note" id="codeh" ${S.flow?.bad ? 'role="alert"' : ''}>${S.flow?.bad || 'Four digits and six characters. Never 0, 1, I or O.'}</p></div><div class="btns"><button class="b ${big ? 'main' : ''}" ${needNet()}>Receive</button>${S.flow?.kind === 'receive' ? btn('Cancel', 'cancel') : ''}</div></form>`
const recvView = () => {
  const f = S.flow, src = f.from ? dn(f.from) : 'the other device', names = f.files?.length > 1 ? f.files.length + ' files' : esc(f.files?.[0]?.n || '')
  if (f.step === 'enter') return `${H('Receive with a code')}<p class="lead">Type the code the other person gave you. You see what it is before anything is saved.</p>${codeForm()}`
  if (f.step === 'finding') return `${H('Looking for the other device')}<p class="lead" role="status">Checking the code with the other device.</p><div>${btn('Cancel', 'cancel', '', '', AF)}</div>`
  if (f.step === 'err') { const e = ERR[f.err]; return `<div role="alert" class="stack">${H(e[0])}<p class="lead">${e[1]}</p></div><div class="btns">${btn(e[2], 'receive', '', 'main', AF)}${btn('Cancel', 'cancel')}</div>` }
  if (f.step === 'lost') return `${H('The connection was lost')}<p class="lead">Nothing is lost: 1.1 of 2.4 MB arrived and is kept. The code still works. Try again to continue where it stopped.</p><div class="btns">${btn('Try again', 'retry', '', 'main', AF)}${btn('Cancel', 'cancel')}</div>`
  if (f.step === 'done') { const hi = f.files.some(x => riskOf(x)[0] === 'high'); return `${H('Saved')}<p class="lead"><b class="name">${esc(f.saved || f.files.map(x => x.n).join(', '))}</b> is in Downloads and arrived unchanged.</p>${hi ? '<p><span class="warnw">High risk.</span> Punch never opens files for you.</p>' : ''}<div class="btns">${btn('Show in folder', 'folder', '', 'main', AF)}${btn('Done', 'cancel')}</div>` }
  return moveView(`Receiving ${f.files?.length > 1 ? names : nm(f.files?.[0]?.n || '')}`, f.from ? dn(f.from) : 'Other device', ME)
}

/* Approvals: who, what, risk, fingerprint, then the buttons. */
const askView = a => askBody(a).replace('id="title"', 'id="atitle"')
const askBody = a => {
  const w = dn(a.dev), wn = a.dev ? nm(w) : esc(w)
  if (a.type === 'file') {
    const hi = a.files.some(x => riskOf(x)[0] === 'high'), many = a.files.length > 1, bad = a.files.find(x => riskOf(x)[0] === 'high') || a.files[0]
    return `${H(`${wn} wants to send you ${many ? a.files.length + ' files' : 'a file'}`)}
    <div class="rows">${a.files.map(x => `<div class="row"><div class="g">${showName(x.n)}<span class="note">${mb(x.s)}, ${esc(x.k)}</span></div></div>`).join('')}</div>
    <div class="risk ${hi ? 'high' : ''}"><p class="${hi ? 'warnw' : 'lab'}">${hi ? 'High risk' : 'No known risk'}</p><p>${many && hi ? showName(bad.n) + ': ' : ''}${riskOf(bad)[1]}</p></div>
    <dl class="kv"><dt>File fingerprint</dt><dd>${a.files.map(x => x.p).join('<br>')}<br><span class="note">The sender should see the same.</span></dd></dl>
    ${a.exists ? `<p><b>${esc(a.files[0].n)}</b> is already in Downloads. Punch can keep both and save this one as <b>invoice (2).pdf</b>.</p>` : ''}
    <div class="btns">${hi ? btn('Decline', 'decline', '', 'main', AF) + btn('Accept', 'accept', '', 'warn') : btn(a.exists ? 'Keep both' : 'Accept', 'accept', '', 'main', AF) + btn('Decline', 'decline')}</div>
    <p class="note">Closing this, or not answering for 2 minutes, means Decline.</p>`
  }
  if (a.type === 'port') return `${H(`${wn} offers you a port`)}<dl class="kv"><dt>Service</dt><dd>Jellyfin, port 8096 (TCP)</dd><dt>Opens here as</dt><dd class="name">localhost:8096</dd></dl><div class="risk"><p class="lab">No known risk to your files</p><p>Programs on this computer will be able to use that service. The other device cannot reach yours.</p></div><div class="btns">${btn('Accept', 'accept', '', 'main', AF)}${btn('Decline', 'decline')}</div><p class="note">Closing this, or not answering for 2 minutes, means Decline.</p>`
  if (a.type === 'shell') return `${H(`${wn} wants to open a terminal on this computer`)}
    <div class="risk high"><p class="warnw">Full control</p><p>It can run any command as you: read, change and delete your files, and install programs.</p></div>
    <div class="box w"><p><b>Did someone ask you to do this?</b></p><p>If a caller, message or website told you to allow this, choose Decline. Nobody from Punch will ever ask.</p></div>
    <dl class="kv"><dt>Unlocked on ${esc(w)}</dt><dd>Just now, with a fingerprint or face</dd><dt>Ends by itself</dt><dd>After 10 minutes without use, or 60 minutes in total</dd><dt>You can stop it</dt><dd>At any time with <kbd>${kill()}</kbd></dd></dl>
    <div class="btns">${btn('Decline', 'decline', '', 'main', AF)}${btn('Allow this once', 'accept', '', 'warn')}</div><p class="note">Closing this, or not answering for 2 minutes, means Decline.</p>`
  if (a.type === 'remove') { const n = S.sess.filter(s => s.dev === a.dev).length; return `${H(`Remove ${wn}?`)}<p>${n ? `Its ${n === 1 ? 'running session ends' : n + ' running sessions end'} at once. ` : ''}It cannot connect again until you pair it with a new code. Files you already received stay.</p><div class="btns">${btn('Keep device', 'decline', '', 'main', AF)}${btn('Remove device', 'accept', '', 'warn')}</div>` }
  if (a.type === 'quit') return `${H('Something is still running')}<p>${S.sess.length === 1 ? '1 session stops' : S.sess.length + ' sessions stop'} if you quit. A file transfer can continue later with the same code only while the sender is running.</p><div class="btns">${btn('Keep running', 'decline', '', 'main', AF)}${btn('Quit and stop', 'accept', '', 'warn')}</div>`
  if (a.type === 'clear') return `${H('Clear the history?')}<p>This also clears it for the <b>punch</b> command on this computer. It cannot be undone.</p><div class="btns">${btn('Keep history', 'decline', '', 'main', AF)}${btn('Clear history', 'accept', '', 'warn')}</div>`
}
const askSheet = () => S.ask ? `<div class="veil"><div class="sheet ask ${['shell', 'remove', 'clear', 'quit'].includes(S.ask.type) ? 'w' : ''}" role="alertdialog" aria-modal="true" aria-labelledby="atitle" id="ask">${askView(S.ask)}</div></div>` : ''

/* Pairing */
const pairView = () => {
  const f = S.flow, n = ['Enter the code', 'Compare the words', 'Choose permissions'], at = { start: 0, show: 0, enter: 0, words: 1, wait: 1, bad: 1, perms: 2 }[f.step]
  const head = `<ol class="steps">${n.map((x, i) => `<li ${i === at ? 'aria-current="step"' : ''}>${i + 1}. ${x}</li>`).join('')}</ol>`
  if (f.step === 'start') return `${head}${H('Pair a device')}<p class="lead">Paired devices find each other without a code. Pairing alone allows nothing: you choose that at the end.</p><div class="btns">${btn('Show a code', 'pairstep', 'show', 'main', AF + needNet())}${btn('Enter a code', 'pairstep', 'enter', '', needNet())}${btn('Cancel', 'cancel')}</div>`
  if (f.step === 'show') return `${head}${H('Enter this code on the other device')}${codeBox('For pairing one device with <b>' + ME + '</b>.', '<p role="status">Waiting for the other device</p>')}`
  if (f.step === 'enter') return `${head}${H('Enter the code from the other device')}<form data-form="pair" class="stack tight"><div class="fld"><label for="code">Code</label><input class="in code" id="code" autocomplete="off" spellcheck="false" maxlength="14" placeholder="0000-XXX-XXX" aria-describedby="codeh" ${AF}><p class="note" id="codeh">${f.bad || 'Four digits and six characters. Never 0, 1, I or O.'}</p></div><div class="btns"><button class="b main">Continue</button>${btn('Cancel', 'cancel')}</div></form>`
  if (f.step === 'words') return `${head}${H(`Does ${nm(f.name)} show the same words?`)}<p class="lead">Compare them face to face or on a call. Do not send them in a message.</p><ol class="words solid" aria-label="Verification words">${['harbor', 'violin', 'candle', 'meadow'].map((x, i) => `<li><span>${i + 1}</span>${x}</li>`).join('')}</ol><div class="box solid"><p><b>Did you start this?</b></p><p>The words show that nobody is in between. They do not help if you pair with a stranger. If someone asked you to do this, stop.</p></div><div class="btns">${btn('They match', 'pairstep', 'wait', 'main')}${btn('They do not match', 'pairstep', 'bad')}</div>`
  if (f.step === 'wait') return `${head}${H(`Waiting for ${nm(f.name)}`)}<p class="lead" role="status">Someone has to confirm the words there too. Until then it needs approval and can do nothing.</p><div>${btn('Cancel', 'cancel', '', '', AF)}</div>`
  if (f.step === 'bad') return `${head}<div role="alert" class="stack">${H('Pairing stopped')}<p class="lead">Different words mean that someone may be between the two devices. Nothing was paired and nothing was shared. Try again with a new code, on another network if you can.</p></div><div class="btns">${btn('Start again', 'pair', '', 'main', AF)}${btn('Cancel', 'cancel')}</div>`
  return `${head}${H(`What may ${nm(f.name)} do?`)}<p class="lead">Everything is off. You can change this at any time.</p>${permList(f.dev)}<div class="btns">${btn('Finish pairing', 'pairdone', '', 'main', AF)}</div>`
}
const permList = id => { const d = S.devs[id]; return `<div class="rows">${PERMS.map(([k, t, n]) => `<div class="row"><div class="g"><span id="p-${id}-${k}">${t}</span><span class="note">${k === 'shell' ? '<span class="warnw">Full control.</span> You are asked every time.' : n}</span></div><button class="sw" role="switch" aria-checked="${!!d.perm[k]}" aria-labelledby="p-${id}-${k}" data-act="perm" data-arg="${id}:${k}"><i></i><span>${d.perm[k] ? 'On' : 'Off'}</span></button></div>${S.warnPerm === id && k === 'shell' ? `<div class="box w solid stack tight" role="alert" style="margin:.75rem 0"><p><b>Did someone ask you to do this?</b></p><p>${esc(d.name)} would be able to ask for a terminal, which gives full control of your account. If a caller, message or website told you to turn this on, keep it off.</p><div class="btns">${btn('Keep it off', 'permno', '', 'main', AF)}${btn('Let it ask', 'permyes', id, 'warn')}</div></div>` : ''}`).join('')}</div>` }
const devState = d => d.pend ? '<b>Needs approval</b>' : d.near ? 'Verified, reachable now' : 'Verified, not reachable now'
const pendView = d => `${H(nm(d.name))}<p class="lead"><b>Needs approval.</b> It can do nothing until you both compare the words.</p><div class="btns">${btn('Compare the words', 'compare', d.id, 'main', AF)}${btn('Remove device', 'remove', d.id, 'warn')}</div>`

/* Ports */
const portView = () => {
  const f = S.flow, sv = SERVICES.find(s => s.id === f.svc)
  if (f.step === 'live') return `${H(`Sharing port ${nm(f.port)}`)}${f.to === 'code' ? codeBox(`For opening <b>${esc(sv ? sv.name : 'a service')}</b>, port ${f.port}, on another computer.`) : `${pathDraw(S.path, ME, dn(f.to))}<p class="lead">${esc(dn(f.to))} can open <b>${esc(sv ? sv.name : 'the service')}</b> on port ${f.port}, and nothing else. This stops when you stop it or quit Punch.</p><div class="btns">${btn(I.stop + 'Stop sharing', 'stopflow', '', 'main', AF)}</div>`}`
  if (S.view === 'loading') return `${H('Share a port')}<p role="status">Looking for running services</p>`
  const none = S.view === 'empty'
  return `${H('Share a port')}<p class="lead">Let another device use one program that runs on this computer. This list is only for you: nothing is shared until you say so.</p>
  <div class="stack tight"><p class="lab" id="svl">${none ? 'No running service found' : 'Running on this computer'}</p>${none ? '<p>Start the program first, or type its port.</p>' : `<div class="rows" role="radiogroup" aria-labelledby="svl">${SERVICES.map(s => `<label class="row"><input type="radio" name="svc" data-act="svc" data-arg="${s.id}" ${f.svc === s.id ? 'checked' : ''}><span class="g"><span>${s.name}</span><span class="note">${s.prog}</span></span><b>${s.port}</b></label>`).join('')}</div>`}
  <div class="btns"><label for="port">Another port</label><input class="in" id="port" inputmode="numeric" maxlength="5" style="width:6rem" placeholder="3000" data-in="port">${['TCP', 'UDP'].map(x => btn(x, 'proto', x, '', `aria-pressed="${f.proto === x}" ${f.proto === x ? 'style="background:var(--surf);border-color:var(--tx)"' : ''}`)).join('')}</div></div>
  ${f.fixed ? '' : `<div class="stack tight"><p class="lab" id="whol">Who can use it?</p>${pick(f.to, 'Anyone with a code', 'One device, once')}</div>`}
  <div class="btns">${btn('Share this port', 'shareport', '', 'main', needNet())}${f.fixed ? btn('Cancel', 'cancel') : ''}</div>`
}

/* Chat: plain text only. Links are not clickable. */
const msgs = id => (S.chats[id] || []).map(([t, me, x]) => `<div class="msg ${me ? 'me' : 'them'}"><time>${t}</time><p><span class="sr">${me ? 'You' : esc(dn(id))}: </span>${esc(x)}</p></div>`).join('')
const chatForm = id => `<form data-form="chat" data-id="${id}" class="btns" style="flex-wrap:nowrap"><input class="in" id="msg" autocomplete="off" aria-label="Message to ${esc(dn(id))}" placeholder="Message to ${esc(dn(id))}" ${S.online ? '' : 'disabled'}><button class="b">Send</button></form>`

/* Terminal */
const OUT = {
  help: 'Example commands: ls, whoami, uptime, df, exit', ls: 'backups  docker-compose.yml  media  notes.txt', whoami: 'mina', uptime: ' 14:22:07 up 41 days,  3:10,  1 user,  load average: 0.08, 0.04, 0.01', df: 'Filesystem      Size  Used Avail Use% Mounted on\n/dev/sda1       916G  402G  468G  47% /', pwd: '/home/mina',
}
const termPick = () => `${H('Open a terminal')}<p class="lead">Choose a computer that allows it. The person there approves every session.</p><div class="rows">${Object.values(S.devs).map(d => d.term ? `<button class="row" data-act="term" data-arg="${d.id}" ${needNet()}>${I[d.kind]}<span class="g"><span>${d.name}</span><span class="note">Allows you to ask</span></span>${I.next}</button>` : `<div class="row">${I[d.kind]}<span class="g"><span class="faint">${d.name}</span><span class="note">${d.pend ? 'Needs approval' : 'A phone never hosts a terminal'}</span></span></div>`).join('')}</div>`
const termWait = () => `${H(`Waiting for ${nm('Home server')}`)}<p class="lead" role="status">Someone there has to approve this session. If nobody answers in 2 minutes, it is declined.</p><div>${btn('Cancel', 'termend', '', '', AF)}</div>`
const termView = () => `<section class="term solid" style="--ts:${S.tz}" aria-label="Terminal on Home server"><div class="thead">${I.term.replace('<svg', '<svg width="20" height="20"')}<strong>Home server</strong><span class="note">${pathWord(S.path)}</span><span class="note" data-t="s:term"></span><span style="flex:1"></span><button class="lk note" data-act="tz" data-arg="-.1" aria-label="Smaller text">A-</button><button class="lk note" data-act="tz" data-arg=".1" aria-label="Larger text">A+</button>${btn('End', 'termend')}</div><div class="tbody" data-scroll="end" data-act="tfocus">${esc(S.term.join('\n'))}${S.term.length ? '\n' : ''}<form class="tline" data-form="term"><label for="tin">mina@home:~$</label><input id="tin" autocomplete="off" autocapitalize="off" spellcheck="false" aria-label="Command on Home server" ${AF}></form></div></section><p class="note"><kbd>F6</kbd> leaves the terminal. Colours, titles, links and clipboard requests from the other computer are blocked or shown as text.</p>`
const termEnded = () => `${H('The session ended')}<p class="lead">You were connected to Home server for <span data-t="lastdur"></span>. The history keeps who, when and how long, but not what you typed.</p><div class="btns">${btn('Open again', 'term', 'home', 'main', AF)}${btn('Done', 'go', 'terminal')}</div>`
const monView = () => `${H(`${nm('Pixel')} is using this computer`)}<div class="term host solid"><div class="thead"><strong>${ME}</strong><span class="note">You are watching. Typing here does nothing.</span></div><div class="tbody" tabindex="0" role="log" aria-label="What Pixel sees and types">${esc('mina@studio:~$ whoami\nmina\nmina@studio:~$ ls Projects\ninvoices  site  thesis\nmina@studio:~$ ')}</div></div>
  <dl class="kv"><dt>Connected for</dt><dd data-t="s:host"></dd><dt>Connection</dt><dd>${pathWord(S.path)}</dd><dt>Ends by itself</dt><dd>After 10 minutes without use, or 60 minutes in total</dd></dl><div class="btns">${btn(I.stop + 'Stop now', 'stop', 'host', 'warn')}${btn('Stop and remove device', 'stopremove', 'pixel', 'warn')}</div>`
const liveBar = () => { const s = S.sess.find(s => s.id === 'host'); return s ? `<div class="live" role="region" aria-label="Someone controls this computer"><i class="dot"></i><span>${esc(dn(s.dev))} controls this computer</span><span data-t="s:host"></span><span class="sp"></span>${S.page === 'monitor' ? '' : btn('Watch', 'go', 'monitor')}${btn('Stop', 'stop', 'host')}<kbd>${kill()}</kbd></div>` : '' }

/* History, settings, network check */
const histView = () => { const r = HIST.filter(h => S.fil === 'all' || h[1] === S.fil), none = !S.hist || S.view === 'empty'; return `${H('History')}${S.view === 'loading' ? '<p role="status">Reading the history</p>' : none ? `<p class="lead">Nothing here yet. Transfers, ports, chats and terminal sessions appear here, without their contents.</p><div>${btn('Send a file', 'send', '', 'main')}</div>` : `<div class="tabs" role="group" aria-label="Show">${[['all', 'All'], ['files', 'Files'], ['port', 'Ports'], ['chat', 'Chats'], ['term', 'Terminal']].map(([k, t]) => btn(t, 'fil', k, '', `aria-pressed="${S.fil === k}"`)).join('')}</div><table class="h"><thead><tr><th scope="col">When</th><th scope="col">What</th><th scope="col">Who</th><th scope="col">Connection</th><th scope="col">Result</th></tr></thead><tbody>${r.map(h => `<tr><td class="note">${h[0]}</td><td class="name"><b>${esc(h[2])}</b></td><td>${esc(h[3])}</td><td>${h[4] === 'direct' ? 'Direct' : 'Through a relay'}</td><td>${h[5]}</td></tr>`).join('')}</tbody></table><p class="note">Shared with the punch command. Kept only on this computer.</p><div>${btn('Clear history', 'clear', '', 'warn')}</div>`}` }
const sw = (k, t, n) => `<div class="row"><div class="g"><span id="s-${k}">${t}</span><span class="note">${n}</span></div><button class="sw" role="switch" aria-checked="${S.set[k]}" aria-labelledby="s-${k}" data-act="set" data-arg="${k}"><i></i><span>${S.set[k] ? 'On' : 'Off'}</span></button></div>`
const fld = (id, t, v, n = '') => `<div class="fld"><label for="${id}">${t}</label><input class="in" id="${id}" value="${v}">${n ? `<p class="note">${n}</p>` : ''}</div>`
const setView = () => `${H('Settings')}
  <section class="set"><h2>This computer</h2>${fld('sname', 'Name other devices see', ME)}<div class="fld"><span class="lab">Save files in</span><div class="btns"><span class="name">Downloads</span>${btn('Change', 'folder')}</div></div>${sw('login', 'Start Punch when I log in', 'Off until you turn it on.')}${sw('tray', 'Keep running when the window closes', S.os === 'linux' ? 'This desktop shows no tray icon, so Punch stays in the window list instead.' : 'Only the tray icon stays. Running sessions continue.')}</section>
  <section class="set"><h2>Connections</h2>${sw('wait', 'Try a direct connection before sending', 'Waits a few seconds before a relay is used.')}${sw('direct', 'Direct only', 'Never sends your data through a relay. Some networks will then not work.')}${fld('ssrv', 'Punch server', 'wss://punch.example', 'Introduces devices to each other. It never sees your code\'s secret part.')}${fld('srel', 'Own relay', '', 'Leave empty to use the public relays.')}<div>${btn('Check this network', 'go', 'network')}</div></section>
  <section class="set"><h2>Terminal</h2>${sw('shell', 'Paired devices may ask for a terminal here', '<span class="warnw">Full control.</span> Each device also needs its own permission, and you approve every session.')}<p>Stop every session at once: <kbd>${kill()}</kbd></p></section>
  <section class="set"><h2>History</h2>${sw('chatlog', 'Record that a chat took place', 'Never the messages.')}</section>
  <section class="set"><h2>Keyboard</h2><dl class="kv">${[[mod('O'), 'Send files'], [mod('E'), 'Receive with a code'], ...L.keys(), [mod(','), 'Settings'], ['F6', 'Next part of the window; leaves the terminal'], ['Esc', 'Back. On a request: Decline'], [kill(), 'Stop every terminal session on this computer, from any program']].map(([k, t]) => `<dt><kbd>${k}</kbd></dt><dd>${t}</dd>`).join('')}</dl></section>
  <section class="set"><h2>About</h2><p>Punch 0.10.0 (example). Updates are signed and checked before they are installed.</p><div>${btn('Check for updates', 'upd')}</div></section>`
const netView = () => S.view === 'loading' ? `${H('Checking this network')}<p role="status">Testing UDP, IPv6, your router and port mapping</p>` : `${H('Network check')}<p class="lead"><b>Direct connections work to some networks.</b> Your router uses a new port for every destination. To another home over IPv4, a relay may be needed.</p><div class="rows">${[['UDP', 'Works', ''], ['IPv6', 'Works', 'Direct if the other side has IPv6 too.'], ['Router', 'Changes its port', 'This blocks direct connections to most home routers.'], ['Port mapping', 'Refused by the router', 'Turn on UPnP in the router, or forward one UDP port to this computer.'], ['Relay', 'Reachable', 'Used only when nothing else works.']].map(r => `<div class="row"><div class="g"><span><b>${r[0]}:</b> ${r[1]}</span>${r[2] ? `<span class="note">${r[2]}</span>` : ''}</div></div>`).join('')}</div><div class="btns">${btn('Check again', 'recheck', '', 'main')}${btn('Copy result', 'copyres')}</div>`

/* Active now */
const sessName = s => ({ send: `Sending ${esc(s.what)}`, receive: `Receiving ${esc(s.what)}`, port: `Port ${esc(s.what)}`, shell: 'Terminal', host: 'Terminal on this computer' })[s.kind]
const sessIcon = s => I[{ send: 'send', receive: 'recv', port: 'port', shell: 'term', host: 'term' }[s.kind]]
const sessNote = s => s.path === 'waiting' ? 'Waiting for the other device' : `${esc(dn(s.dev))}, ${PATHS[s.path === 'trying' ? 'trying' : S.path]}`
const sessRow = s => `<div class="row sess"><span class="i">${sessIcon(s)}</span><div class="g"><span class="name ${s.kind === 'host' ? 'warnw' : ''}">${sessName(s)}</span><span class="note">${sessNote(s)}</span></div><span data-t="s:${s.id}" class="note"></span>${btn('Stop', 'stop', s.id, '', `aria-label="Stop: ${sessName(s)}"`)}</div>`
const offline = () => S.online ? '' : `<div class="ofl solid" role="status">${I.off}<p><b>You are offline.</b> New codes and pairing need a connection. History and settings still work.</p></div>`
const dropView = () => S.drag ? `<div class="drop">${I.send.replace('<svg', '<svg width="40" height="40"')}<p style="font:700 1.5rem var(--d)">Drop to send</p><p>You choose who gets it next. Nothing is sent yet.</p></div>` : ''
const titleBar = (x = '') => { const c = `<button data-act="winclose" aria-label="Close window">${I.x}</button>`, r = `<button data-act="winmin" aria-label="Minimise">${I.min}</button><button data-act="winmax" aria-label="Full size">${I.max}</button>`; return `<div class="tb ${S.os}"><div class="nm">${I.logo}<span>Punch</span>${x}</div><span class="sp"></span><div style="display:flex">${S.os === 'mac' ? c + r : S.os === 'linux' ? c : r + c}</div></div>` }

/* ───────── Behaviour ───────── */
const go = (p, o = {}) => { S.page = p; if ('dev' in o) S.dev = o.dev; S.view = 'normal'; if (!o.keep) S.focus = 1 }
const sess = s => { S.sess = S.sess.filter(x => x.id !== s.id); S.sess.push({ pct: 0, secs: 0, path: S.path, ...s }) }
const startMove = () => {
  const f = S.flow, tot = f.files.reduce((a, x) => a + x.s, 0); f.step = 'trying'; f.tot = tot; f.mb = f.mb || 0; f.sid = 'xfer'
  sess({ id: 'xfer', kind: f.kind, what: f.files.length > 1 ? f.files.length + ' files' : f.files[0].n, dev: f.kind === 'send' ? (f.to === 'code' ? null : f.to) : f.from, path: 'trying', pct: f.mb / tot * 100 })
  say(PATHS.trying); later(2200, () => { if (S.path === 'trying') S.path = 'direct'; f.step = 'moving'; const s = S.sess.find(s => s.id === 'xfer'); if (s) s.path = S.path; S.focus = 1; say(PATHS[S.path]) })
}
const finish = () => { const f = S.flow; S.sess = S.sess.filter(s => s.id !== 'xfer'); if (f && f.sid === 'xfer') { f.step = 'done'; S.focus = 1; say(f.kind === 'send' ? 'Sent' : 'Saved') } }
const parseCode = v => { const c = v.toUpperCase().replace(/[\s-]/g, ''); return !/^\d{4}/.test(c) ? 'A code starts with 4 digits.' : /[01IO]/.test(c.slice(4)) ? 'Codes never contain 0, 1, I or O. Please check the code.' : c.length !== 10 ? 'A code has 4 digits and 6 characters, like ' + CODE + '.' : /[^2-9A-Z]/.test(c.slice(4)) ? 'A code contains only letters and digits.' : '' }
const killAll = () => { if (S.sess.some(s => s.id === 'host')) { S.sess = S.sess.filter(s => s.id !== 'host'); toast('Terminal session stopped.'); if (S.page === 'monitor') L.home() } else toast('No terminal session is running on this computer.') }
const openAsk = a => { S.back = focusKey(document.activeElement); S.ask = a; S.askAt = Date.now(); S.focus = 1; S.hidden = false }
const A = {
  go: p => { S.flow = null; if (p === 'ports') A.ports(); else go(p, { keep: true }) },
  send: () => { S.flow = { kind: 'send', step: 'compose', files: [FILES.invoice], to: L.to?.() || 'code', fixed: !!L.to }; go('send'); toast('Example file added. The real app opens the system file window.') },
  sendto: id => { S.flow = { kind: 'send', step: 'compose', files: [FILES.invoice], to: id, fixed: true }; go('send', { dev: id }) },
  addfile: () => { const f = S.flow.files; f.push(f.length % 2 ? FILES.setup : FILES.invoice) }, rmfile: i => { S.flow.files.splice(+i, 1); S.focus = 1 },
  to: id => { S.flow.to = id }, svc: id => { S.flow.svc = id; S.flow.port = SERVICES.find(s => s.id === id).port }, proto: p => { S.flow.proto = p },
  make: () => { const f = S.flow; f.step = 'checking'; f.chk = 0; S.focus = 1; later(1800, () => { f.step = f.to === 'code' ? 'code' : 'asking'; S.focus = 1; later(f.to === 'code' ? 6000 : 2000, startMove) }) },
  receive: () => { S.flow = { kind: 'receive', step: 'enter' }; go('receive', L.to ? { dev: null } : {}) },
  retry: () => { S.flow.files = [FILES.invoice]; S.flow.mb = 1.1; startMove(); S.focus = 1 },
  cancel: () => { if (S.flow?.sid) S.sess = S.sess.filter(s => s.id !== 'xfer' || S.flow.step === 'moving'); S.flow = null; S.warnPerm = null; token++; L.home(); S.focus = 1 },
  stopflow: () => { const f = S.flow; S.sess = S.sess.filter(s => s.id !== f.sid); S.flow = null; toast(f.kind === 'port' ? 'Stopped sharing.' : 'Stopped. The other device was told.'); L.home(); S.focus = 1 },
  stop: id => { S.sess = S.sess.filter(s => s.id !== id); if (S.flow?.sid === id) S.flow = null; if (id === 'term') S.tstep = 'pick'; if (['send', 'receive', 'monitor'].includes(S.page)) L.home(); toast('Stopped.'); S.focus = 1 },
  stopall: () => { S.sess = []; S.flow = null; S.menu = null; S.tstep = 'pick'; L.home(); toast('Everything stopped.') },
  stopremove: id => { A.stop('host'); openAsk({ type: 'remove', dev: id }) },
  accept: () => {
    if (Date.now() - S.askAt < 500 && !S.freeze) return // a click or Enter meant for something else must not accept
    const a = S.ask; S.ask = null
    if (a.type === 'file') { S.flow = { kind: 'receive', files: a.files, from: a.dev, saved: a.exists ? 'invoice (2).pdf' : '' }; go('receive', { dev: a.dev || null }); startMove() }
    if (a.type === 'port') { sess({ id: 'pin', kind: 'port', what: '8096, Jellyfin, at localhost:8096', dev: a.dev }); toast('Open localhost:8096 in your browser.'); L.home() }
    if (a.type === 'shell') { sess({ id: 'host', kind: 'host', dev: a.dev }); go('monitor', { dev: a.dev }); say('Pixel controls this computer') }
    if (a.type === 'remove') { const n = dn(a.dev); S.sess = S.sess.filter(s => s.dev !== a.dev); delete S.devs[a.dev]; toast(n + ' was removed.'); go('devices', { dev: null }) }
    if (a.type === 'clear') { S.hist = false; S.focus = 1 }
    if (a.type === 'quit') { S.sess = []; S.hidden = true; S.quit = true }
  },
  decline: () => { const a = S.ask; S.ask = null; if (['file', 'port', 'shell'].includes(a.type)) { toast('Declined. The other device was told.'); if (S.flow?.kind === 'receive') { S.flow = null; L.home() } } S.focus = S.back || 1 },
  copy: () => toast('Code copied.'), copyres: () => toast('Result copied.'), share: () => toast('The system share window opens here.'), folder: () => toast('The system folder window opens here.'), upd: () => toast('You have the newest version (example).'),
  device: id => { S.flow = null; S.warnPerm = null; go('device', { dev: id }) }, remove: id => openAsk({ type: 'remove', dev: id }), clear: () => openAsk({ type: 'clear' }),
  perm: a => { const [id, k] = a.split(':'), p = S.devs[id].perm; if (k === 'shell' && !p.shell) { S.warnPerm = id; S.focus = 1 } else p[k] = !p[k] },
  permyes: id => { S.devs[id].perm.shell = true; S.warnPerm = null; S.focus = `perm|${id}:shell` }, permno: () => { S.focus = `perm|${S.warnPerm}:shell`; S.warnPerm = null },
  pair: () => { S.flow = { kind: 'pair', step: 'start', name: 'Tablet', dev: 'tab' }; go('pair', { dev: null }) },
  compare: id => { S.flow = { kind: 'pair', step: 'words', name: dn(id), dev: id }; go('pair') },
  pairstep: s => {
    const f = S.flow; f.step = s; S.focus = 1
    if (s === 'show') later(5000, () => { f.step = 'words'; S.focus = 1 })
    if (s === 'wait') later(1800, () => { S.devs[f.dev] = { ...(S.devs[f.dev] || { id: f.dev, name: f.name, kind: 'phone', sys: 'Android tablet' }), pend: false, near: true, ver: '29 December 2026', perm: {}, there: 'You can send it files. The other side decides about the rest.' }; f.step = 'perms'; S.focus = 1 })
  },
  pairdone: () => { const f = S.flow; S.flow = null; S.warnPerm = null; go('device', { dev: f.dev }); toast(f.name + ' is paired.') },
  ports: () => { S.flow = { kind: 'port', step: 'pick', svc: 'jelly', port: 8096, proto: 'TCP', to: L.to?.() || 'code', fixed: !!L.to }; go('ports', { keep: true }) },
  shareport: () => { const f = S.flow, s = SERVICES.find(x => x.id === f.svc); f.step = 'live'; f.sid = 'port'; sess({ id: 'port', kind: 'port', what: `${f.port}${s ? ', ' + s.name : ''}`, dev: f.to === 'code' ? null : f.to, path: f.to === 'code' ? 'waiting' : S.path }); S.focus = 1 },
  term: id => { S.tstep = 'wait'; S.flow = null; S.focus = 1; go('terminal', { dev: 'home' }); later(2000, () => { S.tstep = 'live'; S.term = ['Connected to Home server. Type help for example commands.']; sess({ id: 'term', kind: 'shell', dev: 'home' }); S.focus = 1 }) },
  termend: () => { const s = S.sess.find(s => s.id === 'term'); S.last = s?.secs || 0; S.sess = S.sess.filter(s => s.id !== 'term'); S.tstep = s ? 'ended' : 'pick'; token++; S.focus = 1 },
  tz: d => { S.tz = Math.min(1.6, Math.max(.9, S.tz + +d)) }, tfocus: () => { if (!String(getSelection())) $('#tin')?.focus() },
  chat: id => { S.flow = null; go('chat', { dev: id }) }, fil: k => { S.fil = k }, set: k => { S.set[k] = !S.set[k] },
  recheck: () => { S.view = 'loading'; later(1500, () => { S.view = 'normal'; S.focus = 1 }) },
  winclose: () => { S.hidden = true; S.ask = null }, winmin: () => { S.hidden = true }, winmax: () => { S.size = S.size === 'fill' ? 'normal' : 'fill'; pv() },
  tray: () => { S.hidden = false; S.quit = false; S.focus = 1 }, menu: () => { S.menu = S.menu ? null : 1; S.focus = 'menu' },
  m: k => { S.menu = null; S.hidden = false; S.quit = false; if (k === 'send') A.send(); if (k === 'recv') A.receive(); if (k === 'quit') { if (S.sess.length) openAsk({ type: 'quit' }); else { S.hidden = true; S.quit = true } } if (k === 'open') S.focus = 1 },
}
const forms = {
  receive: el => { const bad = parseCode($('#code').value); if (bad) { S.flow = { kind: 'receive', step: 'enter', bad }; if (S.page !== 'receive' && !L.inlineCode) go('receive'); S.focus = '#code'; S.keepCode = 1; return } S.flow = { kind: 'receive', step: 'finding' }; go('receive', L.to ? { dev: null } : {}); later(1500, () => openAsk({ type: 'file', dev: null, files: [FILES.invoice] })) },
  pair: () => { const bad = parseCode($('#code').value); if (bad) { S.flow.bad = bad; S.focus = '#code'; return } S.flow.step = 'words'; S.focus = 1 },
  chat: el => { const i = $('#msg'), v = i.value.trim(); if (!v) return; const d = new Date(); (S.chats[el.dataset.id] ||= []).push([d.toTimeString().slice(0, 5), 1, v]); i.value = ''; S.focus = '#msg' },
  term: () => { const i = $('#tin'), v = i.value.trim(); i.value = ''; S.term.push('mina@home:~$ ' + v); if (v === 'exit') return A.termend(); if (v) S.term.push(OUT[v.split(' ')[0]] || v.split(' ')[0] + ': example command not included; type help'); S.focus = '#tin' },
}

/* ───────── Scenes: every screen and state, for review ───────── */
const flow = (kind, step, x = {}) => { S.flow = { kind, step, files: [FILES.invoice], to: 'code', tot: 2.4, mb: 1.5, sid: ['moving', 'trying'].includes(step) ? 'xfer' : undefined, ...x }; S.page = kind === 'port' ? 'ports' : kind; if (x.to && x.to !== 'code') S.dev = x.to; if (x.from) S.dev = x.from; if (S.flow.sid === 'xfer') sess({ id: 'xfer', kind, what: S.flow.files[0].n, dev: x.to || x.from || null, pct: 62, path: step === 'trying' ? 'trying' : S.path }) }
const live = p => { S.page = p }
const SC = {
  home: ['Home', 'Home', () => {}], 'home-active': ['Home', 'Home with sessions running', () => { sess({ id: 'xfer', kind: 'send', what: 'invoice.pdf', dev: 'pixel', pct: 40, tot: 2.4 }); sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: 'home', secs: 754 }) }],
  'home-empty': ['Home', 'First start, nothing yet', () => { S.devs = {}; S.hist = false }], offline: ['Home', 'Offline', () => { S.online = false }], drag: ['Home', 'Files dragged over the window', () => { S.drag = true }],
  send: ['Send', 'Choose files and who gets them', () => { flow('send', 'compose', { files: [FILES.invoice, FILES.setup] }); S.flow.to = 'code' }], 'send-checking': ['Send', 'Checking the file', () => { flow('send', 'checking', { chk: 45 }) }], 'send-code': ['Send', 'Code', () => flow('send', 'code')], 'send-asking': ['Send', 'Waiting for Pixel to accept', () => flow('send', 'asking', { to: 'pixel' })],
  'send-trying': ['Send', 'Trying a direct connection', () => flow('send', 'trying', { to: 'pixel' })], 'send-direct': ['Send', 'Sending, direct', () => { S.path = 'direct'; flow('send', 'moving', { to: 'pixel' }) }], 'send-relay': ['Send', 'Sending, through a relay', () => { S.path = 'relay'; flow('send', 'moving', { to: 'pixel' }) }], 'send-lost': ['Send', 'Connection lost', () => flow('send', 'lost')], 'send-done': ['Send', 'Sent', () => flow('send', 'done', { to: 'pixel' })],
  receive: ['Receive', 'Enter a code', () => flow('receive', 'enter')], 'receive-finding': ['Receive', 'Looking for the other device', () => flow('receive', 'finding')],
  accept: ['Receive', 'Accept: no known risk', () => { flow('receive', 'finding'); openAsk({ type: 'file', dev: null, files: [FILES.invoice] }) }], 'accept-high': ['Receive', 'Accept: high risk', () => { S.dev = 'home'; openAsk({ type: 'file', dev: 'home', files: [FILES.setup] }) }], 'accept-many': ['Receive', 'Accept: several files', () => { S.dev = 'home'; openAsk({ type: 'file', dev: 'home', files: [FILES.invoice, FILES.setup] }) }], 'accept-tricky': ['Receive', 'Accept: disguised name', () => openAsk({ type: 'file', dev: null, files: [FILES.tricky] })], 'accept-exists': ['Receive', 'Accept: name already exists', () => { S.dev = 'pixel'; openAsk({ type: 'file', dev: 'pixel', files: [FILES.invoice], exists: true }) }],
  'receive-moving': ['Receive', 'Receiving', () => flow('receive', 'moving', { from: 'home' })], 'receive-lost': ['Receive', 'Connection lost', () => flow('receive', 'lost')], 'receive-done': ['Receive', 'Saved', () => flow('receive', 'done', { from: 'home' })],
  ...Object.fromEntries(Object.entries({ wrong: 'Wrong code', cancelled: 'Cancelled code', busy: 'Busy code', nohost: 'Nobody waiting', left: 'Other device left' }).map(([k, t]) => ['err-' + k, ['Receive', 'Error: ' + t, () => flow('receive', 'err', { err: k })]])),
  devices: ['Devices', 'All devices', () => live('devices')], 'devices-empty': ['Devices', 'No devices yet', () => { S.devs = {}; live('devices') }], device: ['Devices', 'Pixel and its permissions', () => { S.dev = 'pixel'; live('device') }], 'device-shell': ['Devices', 'Turning terminal access on', () => { S.dev = 'pixel'; S.warnPerm = 'pixel'; live('device') }], 'device-pending': ['Devices', 'Needs approval', () => { S.dev = 'work'; live('device') }], remove: ['Devices', 'Remove a device', () => { S.dev = 'pixel'; live('device'); sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: 'pixel', secs: 60 }); openAsk({ type: 'remove', dev: 'pixel' }) }],
  pair: ['Pairing', 'Start', () => flow('pair', 'start', { name: 'Tablet', dev: 'tab' })], 'pair-code': ['Pairing', '1. Show a code', () => flow('pair', 'show', { name: 'Tablet', dev: 'tab' })], 'pair-enter': ['Pairing', '1. Enter a code', () => flow('pair', 'enter', { name: 'Tablet', dev: 'tab' })], 'pair-words': ['Pairing', '2. Compare the words', () => flow('pair', 'words', { name: 'Work laptop', dev: 'work' })], 'pair-wait': ['Pairing', '2. Waiting for the other side', () => flow('pair', 'wait', { name: 'Work laptop', dev: 'work' })], 'pair-bad': ['Pairing', 'Words do not match', () => flow('pair', 'bad', { name: 'Work laptop', dev: 'work' })], 'pair-perms': ['Pairing', '3. Choose permissions', () => { S.devs.work.pend = false; flow('pair', 'perms', { name: 'Work laptop', dev: 'work' }) }],
  terminal: ['Terminal', 'Choose a computer', () => { S.dev = 'home'; live('terminal') }], 'terminal-wait': ['Terminal', 'Waiting for approval', () => { S.dev = 'home'; live('terminal'); S.tstep = 'wait' }], 'terminal-live': ['Terminal', 'Connected to Home server', () => { S.dev = 'home'; live('terminal'); S.tstep = 'live'; S.term = ['Connected to Home server. Type help for example commands.', 'mina@home:~$ ls', OUT.ls]; sess({ id: 'term', kind: 'shell', dev: 'home', secs: 72 }) }], 'terminal-ended': ['Terminal', 'Session ended', () => { S.dev = 'home'; live('terminal'); S.tstep = 'ended'; S.last = 724 }],
  'shell-ask': ['Terminal', 'Pixel asks to control this computer', () => { S.dev = 'pixel'; S.devs.pixel.perm.shell = true; openAsk({ type: 'shell', dev: 'pixel' }) }], monitor: ['Terminal', 'Watching Pixel use this computer', () => { S.dev = 'pixel'; S.devs.pixel.perm.shell = true; sess({ id: 'host', kind: 'host', dev: 'pixel', secs: 252 }); live('monitor') }], 'monitor-else': ['Terminal', 'Being controlled, on another screen', () => { S.dev = 'pixel'; sess({ id: 'host', kind: 'host', dev: 'pixel', secs: 252 }); live('history') }],
  ports: ['Ports', 'Pick a running service', () => { flow('port', 'pick', { svc: 'jelly', port: 8096, proto: 'TCP' }) }], 'ports-loading': ['Ports', 'Looking for services', () => { flow('port', 'pick', { svc: 'jelly', port: 8096, proto: 'TCP' }); S.view = 'loading' }], 'ports-empty': ['Ports', 'No service found', () => { flow('port', 'pick', { port: 3000, proto: 'TCP' }); S.view = 'empty' }], 'ports-code': ['Ports', 'Shared with a code', () => { flow('port', 'live', { svc: 'jelly', port: 8096, sid: 'port' }); sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: null, path: 'waiting' }) }], 'ports-live': ['Ports', 'Shared with Pixel', () => { flow('port', 'live', { svc: 'jelly', port: 8096, to: 'pixel', sid: 'port' }); sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: 'pixel', secs: 340 }) }], 'port-ask': ['Ports', 'Accept a port', () => openAsk({ type: 'port', dev: null })],
  chat: ['Chat', 'Chat with Pixel', () => { S.dev = 'pixel'; live('chat') }], 'chat-empty': ['Chat', 'No messages yet', () => { S.dev = 'home'; live('chat') }],
  history: ['History and settings', 'History', () => live('history')], 'history-empty': ['History and settings', 'History, empty', () => { S.hist = false; live('history') }], 'history-loading': ['History and settings', 'History, loading', () => { S.view = 'loading'; live('history') }], settings: ['History and settings', 'Settings', () => live('settings')], network: ['History and settings', 'Network check', () => live('network')], 'network-loading': ['History and settings', 'Network check, running', () => { live('network'); S.view = 'loading' }],
  tray: ['Tray', 'Tray menu', () => { sess({ id: 'xfer', kind: 'send', what: 'invoice.pdf', dev: 'pixel', pct: 40, tot: 2.4 }); S.menu = 1; S.focus = 'menu' }], closed: ['Tray', 'Window closed, still running', () => { sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: 'pixel', secs: 340 }); S.hidden = true }], quit: ['Tray', 'Quit while something runs', () => { sess({ id: 'port', kind: 'port', what: '8096, Jellyfin', dev: 'pixel', secs: 340 }); openAsk({ type: 'quit' }) }],
}
const scene = id => { token++; const fr = S?.freeze; S = reset(); S.freeze = fr; S.scene = id; S.focus = 1; (SC[id] || SC.home)[2](); if (L.enter) L.enter(id); if (S.freeze) S.askAt = 0; if (S.menu && S.os === 'linux') { S.menu = null; S.focus = 1; toast('This Linux example has no tray, so there is no tray menu. Punch keeps a normal window.') } render(); if (location.hash.slice(1) !== id) history.replaceState(null, '', location.pathname + location.search + '#' + id); pv() }

/* ───────── Mockup controls, desktop and rendering ───────── */
const pv = () => {
  const o = (v, t, c) => `<option value="${v}" ${c === v ? 'selected' : ''}>${t}</option>`, groups = [...new Set(Object.values(SC).map(s => s[0]))]
  const html = `<b>${L.title}</b><label>Screen <select id="pv-sc" data-pv="scene">${groups.map(g => `<optgroup label="${g}">${Object.entries(SC).filter(([, s]) => s[0] === g).map(([k, s]) => o(k, s[1], S.scene)).join('')}</optgroup>`).join('')}</select></label><button data-pvb="-1">Previous</button><button data-pvb="1">Next</button>
  <label>System <select data-pv="os">${o('win', 'Windows', S.os)}${o('mac', 'macOS', S.os)}${o('linux', 'Linux without a tray', S.os)}</select></label><label>Connection <select data-pv="path">${o('direct', 'Direct', S.path)}${o('relay', 'Relay', S.path)}</select></label><label>Window <select data-pv="size">${o('normal', 'Normal', S.size)}${o('small', 'Small', S.size)}${o('fill', 'Full', S.size)}</select></label><label>Text <select data-pv="text">${[100, 150, 200].map(t => o(String(t), t + '%', String(S.text))).join('')}</select></label><label><input type="checkbox" data-pv="calm" ${S.calm ? 'checked' : ''}> No effects</label>`
  if ($('#pv').innerHTML && pv.last === html) return; const a = document.activeElement?.dataset, k = a?.pv ? `[data-pv="${a.pv}"]` : a?.pvb ? `[data-pvb="${a.pvb}"]` : ''; $('#pv').innerHTML = pv.last = html; if (k) $(k, $('#pv'))?.focus()
}
const trayMenu = () => S.menu ? `<div class="menu" role="menu" aria-label="Punch" id="menu" style="${S.os === 'win' ? 'bottom:42px;right:8px' : 'top:42px;right:8px'}">${S.sess.length ? S.sess.map(s => `<p>${sessName(s)}<br>${sessNote(s)}</p>`).join('') + '<hr>' : '<p>Nothing is running</p><hr>'}<button role="menuitem" data-act="m" data-arg="open">Open Punch</button><button role="menuitem" data-act="m" data-arg="send">Send files</button><button role="menuitem" data-act="m" data-arg="recv">Receive with a code</button><hr>${S.sess.length ? '<button role="menuitem" data-act="stopall">Stop everything</button>' : ''}<button role="menuitem" data-act="m" data-arg="quit">Quit Punch</button></div>` : ''
const osBar = () => { const live = S.sess.some(s => s.id === 'host'), tray = S.os === 'linux' || S.quit ? '' : `<button data-act="${L.trayAct || 'menu'}" data-menu="1" id="traybtn" aria-haspopup="${L.trayAct ? 'dialog' : 'menu'}" aria-label="Punch in the ${S.os === 'win' ? 'notification area' : 'menu bar'}${live ? ', someone controls this computer' : S.sess.length ? ', something is running' : ''}">${I.logo}${live ? '<b>In control: Pixel</b>' : S.sess.length ? '<b>' + S.sess.length + '</b>' : ''}</button>`; return `<div class="bar">${S.os === 'mac' ? '<b>Punch</b>' : S.hidden || S.os === 'win' ? `<button data-act="tray">${I.logo} Punch</button>` : '<span>Activities</span>'}<span class="sp"></span>${tray}<span>14:22</span></div>` }
const focusKey = el => !el || el === document.body ? null : el.id ? '#' + el.id : el.dataset?.act ? el.dataset.act + '|' + (el.dataset.arg || '') : null
const byKey = k => !k ? null : k[0] === '#' ? $(k) : $$('#desk [data-act]').find(e => e.dataset.act + '|' + (e.dataset.arg || '') === k)
const seen = e => e?.offsetParent && e.getClientRects().length
// A new page or request opens at its top. Its button gets the focus only if it can be seen there; otherwise the title does.
const place = f => {
  if (f === 'menu') return $('#menu [role=menuitem]')?.focus()
  if (S.hidden) return ($('#traybtn') || $('.bar button'))?.focus()
  if (typeof f === 'string') { const e = byKey(f); if (seen(e)) return e.focus({ focusVisible: true }) }
  const root = $('#ask') || $('.app'), alert = $('.box[role=alert]', root), title = $('#atitle') || $('#title')
  let e = alert ? $(`[${AF}]`, alert) : $(`[${AF}]`, root)
  if (alert && seen(e)) { alert.scrollIntoView({ block: 'center' }); return e.focus({ focusVisible: true, preventScroll: true }) }
  if (!seen(e)) e = title
  if (!seen(e)) { const p = $$('[data-pane]').find(seen); e = p && (p.querySelector('[aria-current]') || $$('button,input', p).find(seen)) }
  if (!e) return
  const box = e.closest('.sheet,.scroll'), top = e.closest('.card')
  if (box && !e.matches('#tin')) { box.scrollTop = 0; if (top) box.scrollTop = top.getBoundingClientRect().top - box.getBoundingClientRect().top - 12; if (e.getBoundingClientRect().bottom > box.getBoundingClientRect().bottom - 4 && seen(title)) e = title }
  e.focus({ focusVisible: true, preventScroll: !e.matches('#tin') })
}
let last = ''
const render = () => {
  document.documentElement.style.fontSize = S.text === 100 ? '' : S.text / 100 * 16 + 'px'
  const inert = S.ask && L.modal ? 'inert' : ''
  const win = `<main class="app ${S.calm ? 'calm' : ''} ${L.cls?.() || ''}" data-size="${S.size}" ${S.hidden ? 'hidden' : ''} aria-label="Punch window">${L.view(inert)}${L.modal ? askSheet() : ''}${dropView()}${S.toast ? `<div class="toast">${esc(S.toast)}</div>` : ''}</main>`
  const stage = `<div id="stage" class="${S.os}">${win}${S.hidden ? `<p id="hint">${S.quit ? 'Punch is not running.' : S.os === 'linux' ? 'Punch is minimised. It is still running and stays in the window list.' : 'The window is closed. Punch is still running: use its icon.'}</p>` : ''}</div>`
  const html = (S.os === 'win' ? stage + osBar() : osBar() + stage) + trayMenu()
  if (html !== last) {
    const a = document.activeElement, fk = $('#desk').contains(a) ? focusKey(a) : null, sel = a?.selectionStart, vals = {}, sc = {}
    $$('#desk input[id]').forEach(i => { if (!i.type.match(/radio|checkbox/)) vals[i.id] = i.value }); $$('#desk [data-scroll]').forEach(e => { sc[e.dataset.scroll] = e.scrollTop })
    $('#desk').innerHTML = last = html
    for (const id in vals) { const i = $('#' + id); if (i && (id !== 'code' || S.keepCode || S.flow?.step === 'enter' || !S.flow)) i.value = vals[id] }
    S.keepCode = 0
    $$('#desk [data-scroll]').forEach(e => { e.scrollTop = e.dataset.scroll === 'end' ? 1e6 : sc[e.dataset.scroll] || 0 })
    if (!S.focus && fk) { const e = byKey(fk); if (e) { e.focus({ preventScroll: true }); try { if (sel != null) e.setSelectionRange(sel, sel) } catch {} } else S.focus = 1 }
  }
  patch(); L.after?.()
  if (S.focus) { const f = S.focus; S.focus = 0; place(f) }
}
const dur = s => { s = Math.floor(s); return s >= 3600 ? `${Math.floor(s / 3600)} h ${Math.floor(s / 60) % 60} min` : `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}` }
const patch = () => {
  const f = S.flow, pct = f?.step === 'checking' ? f.chk || 0 : f?.tot ? (f.mb || 0) / f.tot * 100 : 0
  $$('[data-bar]').forEach(b => { const v = b.dataset.bar === 'flow' ? pct : S.sess.find(s => s.id === b.dataset.bar)?.pct || 0; b.firstElementChild.style.width = v + '%'; b.setAttribute('aria-valuenow', Math.round(v)) })
  $$('[data-t]').forEach(e => { const k = e.dataset.t, s = S.sess.find(s => 's:' + s.id === k), v = k === 'flowpct' ? Math.round(pct) + '%' : k === 'flowmb' ? `${Math.round(pct)}%, ${(f?.mb || 0).toFixed(1)} of ${mb(f?.tot || 0)}` : k === 'flowrate' ? 'About ' + Math.max(1, Math.ceil(((f?.tot || 0) - (f?.mb || 0)) / .5)) + ' s left' : k === 'lastdur' ? dur(S.last || 0) : s ? (['send', 'receive'].includes(s.kind) ? (s.path === 'trying' ? '' : Math.round(s.pct) + '%') : s.path === 'waiting' ? '' : dur(s.secs)) : ''; if (e.textContent !== v) e.textContent = v })
}
const tick = () => {
  if (S.freeze) return; const f = S.flow
  if (f?.step === 'checking') f.chk = Math.min(100, (f.chk || 0) + 11)
  for (const s of [...S.sess]) { s.secs += .2; if (s.id === 'xfer') { if (f?.sid === 'xfer') { if (f.step === 'moving') { f.mb += Math.max(.1, f.tot / 60); s.pct = Math.min(100, f.mb / f.tot * 100); if (f.mb >= f.tot) { finish(); render() } } } else if (s.path !== 'trying') { s.pct += .8; if (s.pct >= 100) { finish(); toast(`${s.what} ${s.kind === 'send' ? 'was sent' : 'was saved'}.`); render() } } } }
  patch()
}
const run = (el, e) => { if (el.getAttribute('aria-disabled') === 'true') { toast(el.dataset.why || 'Not available now.'); return render() } const f = A[el.dataset.act] || L.acts?.[el.dataset.act]; if (!f) return; if (el.dataset.act !== 'menu' && el.dataset.act !== 'm') S.menu = null; f(el.dataset.arg, el); render() }
const boot = () => {
  S = { freeze: new URLSearchParams(location.search).has('freeze') }
  const q = new URLSearchParams(location.search); for (const k of ['os', 'size', 'path']) if (q.get(k)) S[k] = q.get(k); pathPick = q.get('path') || pathPick; if (q.get('text')) S.text = +q.get('text'); if (q.has('calm')) S.calm = true
  scene(location.hash.slice(1) || 'home')
  addEventListener('hashchange', () => { if (location.hash.slice(1) !== S.scene) scene(location.hash.slice(1)) })
  document.addEventListener('click', e => {
    const p = e.target.closest('[data-pvb]'); if (p) { const k = Object.keys(SC), i = k.indexOf(S.scene); return scene(k[(i + +p.dataset.pvb + k.length) % k.length]) }
    const el = e.target.closest('[data-act]'); if (el && !(el.matches('input') && e.type === 'click')) return run(el, e)
    if (S.menu && !e.target.closest('#menu')) { S.menu = null; render() }
  })
  document.addEventListener('contextmenu', e => { if (e.target.closest('[data-menu]')) { e.preventDefault(); if (!S.menu) A.menu(); render() } })
  document.addEventListener('change', e => {
    const p = e.target.dataset.pv; if (p === 'scene') return scene(e.target.value)
    if (p) { S[p] = p === 'calm' ? e.target.checked : p === 'text' ? +e.target.value : e.target.value; if (p === 'path') pathPick = e.target.value; if (p === 'os') { S.menu = null; L.enter?.(S.scene) } render(); return pv() }
    if (e.target.matches('input[type=radio][data-act]')) run(e.target, e)
  })
  document.addEventListener('input', e => { if (e.target.dataset.in === 'port') { const v = +e.target.value; if (v > 0 && v < 65536) { S.flow.port = v; S.flow.svc = null; render() } } L.input?.(e) })
  document.addEventListener('submit', e => { e.preventDefault(); const b = $('button[aria-disabled=true]', e.target); if (b) { toast(b.dataset.why); return render() } forms[e.target.dataset.form]?.(e.target); render() })
  document.addEventListener('keydown', e => {
    if (e.target.closest?.('#pv')) return
    if ((e.ctrlKey && e.altKey) && e.code === 'KeyK') { e.preventDefault(); killAll(); return render() }
    if (S.menu) { const it = $$('#menu [role=menuitem]'), i = it.indexOf(document.activeElement); if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); return it[(i + (e.key === 'ArrowDown' ? 1 : -1) + it.length) % it.length].focus() } if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); S.menu = null; render(); return $('#traybtn')?.focus() } }
    if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && e.target.closest('[data-menu]')) { e.preventDefault(); if (!S.menu) A.menu(); return render() }
    if (S.ask && $('#ask')) { if (e.key === 'Escape') { e.preventDefault(); A.decline(); return render() } if (e.key === 'Tab' && L.modal) { const it = $$('#ask button, #ask [tabindex="0"]'), i = it.indexOf(document.activeElement); e.preventDefault(); return it[(i + (e.shiftKey ? -1 : 1) + it.length) % it.length].focus() } if (L.modal) return }
    if (e.key === 'F6') { e.preventDefault(); const p = $$('[data-pane]').filter(x => x.offsetParent && !x.closest('[inert]')), i = p.findIndex(x => x.contains(document.activeElement)), n = p[(i + (e.shiftKey ? -1 : 1) + p.length) % p.length], t = n && (n.querySelector('[aria-current],#tin') || $$('button,input,[tabindex="0"]', n).find(seen)); return t?.focus({ focusVisible: true }) }
    if (L.key?.(e)) { e.preventDefault(); return render() }
    if (e.target.matches('#tin')) return // every other key belongs to the terminal
    const m = e.ctrlKey || e.metaKey
    if (m && !e.altKey && e.key.toLowerCase() === 'o') { e.preventDefault(); A.send(); return render() }
    if (m && !e.altKey && e.key.toLowerCase() === 'e') { e.preventDefault(); A.receive(); return render() }
    if (m && e.key === ',') { e.preventDefault(); A.go('settings'); S.focus = 1; return render() }
    if (e.key === 'Escape' && (S.flow || S.warnPerm)) { e.preventDefault(); if (S.warnPerm) A.permno(); else if (['moving', 'live'].includes(S.flow.step)) { S.flow = null; L.home(); S.focus = 1 } else A.cancel(); render() }
  })
  let depth = 0; const isF = e => [...(e.dataTransfer?.types || [])].includes('Files')
  addEventListener('dragenter', e => { if (isF(e)) { e.preventDefault(); depth++; if (!S.drag) { S.drag = true; render() } } }); addEventListener('dragover', e => { if (isF(e)) e.preventDefault() })
  addEventListener('dragleave', e => { if (isF(e) && --depth <= 0) { depth = 0; S.drag = false; render() } })
  addEventListener('drop', e => { if (!isF(e)) return; e.preventDefault(); depth = 0; S.drag = false; const fs = [...e.dataTransfer.files].map(f => ({ n: f.name, s: f.size / 1e6, k: (f.name.split('.').pop() || 'unknown').toUpperCase() + ' file', p: 'made when checked' })); if (fs.length && !S.ask) { const to = L.to?.() || 'code'; S.flow = { kind: 'send', step: 'compose', files: fs, to, fixed: !!L.to }; go('send') } render() })
  setInterval(tick, 200)
}
