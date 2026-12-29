const pop = () => S.os !== 'linux' && !S.pinned
const bigPage = () => ['terminal', 'monitor'].includes(S.page) && (S.page === 'monitor' || S.tstep === 'live')
const near = () => Object.values(S.devs).filter(d => !d.pend)
const opts = () => {
  const q = (S.q || '').trim().toLowerCase(), o = (g, id, icon, t, act, arg = '', note = '', key = '', words = '') => ({ g, id, icon, t, act, arg, note, key, words })
  const compact = q.replace(/[\s-]/g, '')
  if (/^\d{4}/.test(compact)) return compact.length === 10 && !parseCode(q) ? [o('Code', 'usecode', 'recv', 'Receive with this code', 'usecode', '', 'You see what it is before anything is saved')] : []
  const base = [
    o('Start', 'c-send', 'send', 'Send files', 'send', '', '', mod('O'), 'share upload code'), o('Start', 'c-recv', 'recv', 'Receive with a code', 'receive', '', '', mod('E'), 'download get'),
    o('Start', 'c-port', 'port', 'Share a port', 'ports', '', '', '', 'forward service jellyfin 8096 localhost'), o('Start', 'c-term', 'term', 'Open a terminal', 'go', 'terminal', '', '', 'shell ssh'),
    o('Devices', 'c-pair', 'plus', 'Pair a device', 'pair', '', '', '', 'add new'),
    o('More', 'c-hist', 'hist', 'History', 'go', 'history', '', '', 'log'), o('More', 'c-set', 'set', 'Settings', 'go', 'settings', '', mod(','), 'preferences relay server'), o('More', 'c-net', 'devices', 'Check this network', 'go', 'network', '', '', 'doctor direct relay ipv6 nat'),
  ]
  const devs = Object.values(S.devs).map(d => o('Devices', 'd-' + d.id, d.kind, d.name, 'device', d.id, d.pend ? 'Needs approval' : d.near ? 'Reachable now' : 'Not reachable now', '', d.sys))
  if (!q) return [...base.slice(0, 4), ...devs, ...base.slice(4)]
  const extra = [...S.sess.map(s => o('Running', 'x-' + s.id, 'stop', 'Stop: ' + sessName(s).replace(/<[^>]*>/g, ''), 'stop', s.id, dn(s.dev))), ...near().flatMap(d => [o('Devices', 's-' + d.id, 'send', 'Send files to ' + d.name, 'sendto', d.id), o('Devices', 'h-' + d.id, 'chat', 'Chat with ' + d.name, 'chat', d.id), ...(d.term ? [o('Devices', 't-' + d.id, 'term', 'Open a terminal on ' + d.name, 'term', d.id, '', '', 'shell')] : [])])]
  const all = [...extra.filter(x => x.g === 'Running'), ...base, ...devs, ...extra.filter(x => x.g !== 'Running')]
  return all.filter(x => q.split(/\s+/).every(w => (x.t + ' ' + x.words + ' ' + x.note).toLowerCase().includes(w))).sort((a, b) => b.t.toLowerCase().startsWith(q) - a.t.toLowerCase().startsWith(q))
}
const listHtml = () => {
  const o = opts(); S.sel = Math.min(S.sel || 0, Math.max(0, o.length - 1)); const gs = [...new Set(o.map(x => x.g))], q = S.q || ''
  return o.length ? gs.map((g, gi) => `<div role="group" aria-labelledby="g${gi}"><h2 id="g${gi}" role="presentation">${g}</h2>${o.map((x, i) => x.g === g ? `<div class="op" role="option" id="o-${x.id}" aria-selected="${i === S.sel}" data-act="opt" data-arg="${i}">${I[x.icon]}<span class="g"><span class="name">${esc(x.t)}</span>${x.note ? `<span class="note">${esc(x.note)}</span>` : ''}</span>${x.key ? `<kbd>${x.key}</kbd>` : ''}</div>` : '').join('')}</div>`).join('') : `<p style="padding:1rem">${/^\d{4}/.test(q) ? (q.replace(/[\s-]/g, '').length >= 10 ? parseCode(q) : 'Keep typing: a code has 4 digits and 6 characters.') : 'No command or device matches. Try “send”, “port” or a device name.'}</p>`
}
const palette = () => `<section class="pal" data-pane aria-label="Commands">${offline()}<div class="find">${I.logo}<input id="q" role="combobox" aria-expanded="true" aria-controls="opts" aria-autocomplete="list" aria-label="Type a code, a command or a device" placeholder="Code, command or device" autocomplete="off" spellcheck="false" ${S.page === 'home' ? AF : ''}>${pop() ? `<button class="ic" data-act="pin" aria-label="Keep open as a window" title="Keep open as a window">${I.pin}</button>` : ''}</div><div class="plist scroll" data-scroll="pal">${S.sess.length ? `<section class="now"><h2>Active now</h2>${S.sess.map(sessRow).join('')}</section>` : ''}<div id="opts" role="listbox" aria-label="Commands and devices">${listHtml()}</div></div></section>`
const d3device = () => { const d = S.devs[S.dev]; if (!d) return overview(); return d.pend ? pendView(d) : `${H(nm(d.name))}<p class="lead">${d.sys}. ${d.near ? 'Reachable now.' : 'Not reachable now.'}</p><div class="btns">${btn('Send files', 'sendto', d.id, 'main', AF + needNet())}${btn('Chat', 'chat', d.id)}${d.term ? btn('Terminal', 'term', d.id, '', needNet()) : ''}</div><section class="stack tight"><h2>What ${esc(d.name)} may do here</h2>${permList(d.id)}</section><section class="stack tight"><h2>What you may do there</h2><p>${d.there}</p></section><p class="note">Words compared on ${d.ver}.</p><div>${btn('Remove device', 'remove', d.id, 'warn')}</div>` }
const d3devices = () => { const ds = Object.values(S.devs); return `${H('Devices')}${ds.length ? `<div class="rows">${ds.map(d => `<button class="row" data-act="device" data-arg="${d.id}">${I[d.kind]}<span class="g"><span>${esc(d.name)}</span><span class="note">${devState(d)}</span></span>${I.next}</button>`).join('')}</div>` : '<p class="lead">No paired devices yet. Pair one to send without a code.</p>'}<div>${btn('Pair a device', 'pair', '', 'main', needNet())}</div>` }
const overview = () => `<h1 class="t">Drop files here</h1><p class="lead">${S.hist ? 'Or type what you want on the left: a code, a command or a device.' : 'Nothing sent yet. Choose a file to make your first code.'}</p><div>${btn('Choose files', 'send', '', 'main', needNet())}</div>${S.devs.pixel ? `<section class="stack tight ovr"><h2>Last connection</h2>${pathDraw(S.path, ME, 'Pixel')}</section>` : ''}`
const d3chat = () => { const m = msgs(S.dev); return `${H('Chat with ' + nm(dn(S.dev)))}${m ? `<div class="msgs" role="log">${m}</div>` : '<p class="lead">No messages yet. Messages are gone when you quit Punch.</p>'}${chatForm(S.dev)}` }
const PG = { home: overview, send: sendView, receive: recvView, devices: d3devices, device: d3device, pair: pairView, ports: () => portView(), terminal: () => ({ pick: termPick, wait: termWait, live: termView, ended: termEnded })[S.tstep](), monitor: monView, chat: d3chat, history: histView, settings: setView, network: netView }
L = {
  h: 'h1', title: 'Mockup D3: compact, type anything', modal: false, trayAct: 'tpop',
  home: () => { S.page = 'home'; S.q = '' }, keys: () => [[mod('K'), 'Type a code, a command or a device']],
  enter: () => { S.sel = 0; S.q = '' },
  cls: () => { const c = pop() ? 'pop ' + (bigPage() && !S.ask ? 'big' : '') : ''; return c + (S.ask ? ' asking' : '') },
  view: () => {
    const at = S.ask || S.page !== 'home' ? 'page' : 'home', duo = !pop() && !S.ask && !bigPage()
    const hint = S.ask ? [['Esc', 'Decline']] : at === 'home' ? [['↑↓', 'Choose'], ['Enter', 'Open'], ...(duo ? [] : [['Esc', 'Close']])] : S.page === 'terminal' && S.tstep === 'live' ? [['F6', 'Leave the terminal']] : [['Esc', 'Back'], [mod('K'), 'Commands']]
    const body = S.ask ? `<div class="stack"><div class="ask solid" role="alertdialog" aria-labelledby="atitle" id="ask">${askView(S.ask)}</div></div>` : `<div class="stack">${(PG[S.page] || overview)()}</div>`
    L.at = at
    return `${pop() ? '' : titleBar()}${liveBar()}<div class="d3 ${duo ? 'duo' : ''}">${S.ask ? '' : palette()}<section class="pg" data-pane aria-label="${S.ask ? 'Request' : 'Page'}">${S.ask ? '' : `<div class="crumb back"><button class="lk" data-act="back">${I.back}Back</button></div>`}<div class="pgb scroll ${S.ask ? 'solid' : ''}" data-scroll="${S.page}">${body}</div></section></div><footer class="hints">${hint.map(([k, t]) => `<span><kbd>${k}</kbd> ${t}</span>`).join('')}<span class="sp"></span>${pop() ? '' : S.os === 'linux' ? '' : `<button class="lk note" data-act="pin">Back to the ${S.os === 'win' ? 'notification area' : 'menu bar'}</button>`}</footer>`
  },
  after: () => { $('.app')?.setAttribute('data-at', L.at); const q = $('#q'); if (q) { if (q.value !== (S.q || '')) q.value = S.q || ''; const s = $('.op[aria-selected=true]'); if (s) q.setAttribute('aria-activedescendant', s.id); else q.removeAttribute('aria-activedescendant') } if (S.focus2) { S.focus2 = 0; $('#q')?.focus() } },
  input: e => { if (e.target.id === 'q') { S.q = e.target.value; S.sel = 0; $('#opts').innerHTML = listHtml(); last = ''; L.after(); say(opts().length + ' results') } },
  acts: {
    opt: i => { const o = opts()[+i]; if (!o) return; if (o.act === 'usecode') { S.q = ''; S.flow = { kind: 'receive', step: 'finding' }; go('receive'); later(1500, () => openAsk({ type: 'file', dev: null, files: [FILES.invoice] })); return } if (!S.online && !['go', 'device', 'chat', 'stop'].includes(o.act)) { toast('You are offline. New codes need Punch\'s server.'); return } S.q = ''; S.sel = 0; (A[o.act] || L.acts[o.act])(o.arg); S.focus = 1 },
    back: () => { const p = S.page; S.warnPerm = null; if (S.flow && !['moving', 'live', 'trying'].includes(S.flow.step)) token++; S.flow = null; if (p === 'network') S.page = 'settings'; else L.home(); S.focus = 1 },
    pin: () => { S.pinned = !S.pinned; S.focus = 1 }, tpop: () => { if (S.hidden || S.quit) A.tray(); else { S.hidden = true } },
  },
  key: e => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'k') { L.home(); if (S.flow && S.flow.sid) S.flow = null; S.hidden = false; S.focus = '#q'; return true }
    if (e.target.id === 'q') {
      const n = opts().length
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { S.sel = n ? (S.sel + (e.key === 'ArrowDown' ? 1 : -1) + n) % n : 0; setTimeout(() => $('.op[aria-selected=true]')?.scrollIntoView({ block: 'nearest' })); return true }
      if (e.key === 'Enter') { L.acts.opt(S.sel); return true }
      if (e.key === 'Escape') { if (S.q) S.q = ''; else if (S.page === 'home' && pop()) S.hidden = true; else L.acts.back(); return true }
    } else if (e.key === 'Escape' && !e.target.matches('#tin') && !S.warnPerm) { L.acts.back(); return true }
  },
}
