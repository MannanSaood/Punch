<script lang="ts">
  // One terminal of a computer, on a page of its own. What it shows was
  // filtered in Rust: no links, no clipboard, no title. Nothing else from other
  // devices appears here, because a script in this page could type.
  import './style.css'
  import { FitAddon } from '@xterm/addon-fit'
  import { Terminal } from '@xterm/xterm'
  import { onMount } from 'svelte'
  import { problem, terminal } from '../shared/api.ts'
  import { bytes, connection, isOver, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import Wall from '../shared/alive/Wall.svelte'
  import Icon from './Icon.svelte'
  import { changed, combined, isReply, KEYS, tapped, type Held, type Key } from './keys.ts'
  import Problem from './Problem.svelte'
  import { watchTextSize } from './size.ts'
  import { say } from './text.ts'

  let place: HTMLDivElement
  let screen: Terminal | undefined
  let name = $state('')
  let session = $state<Session>()
  let error = $state('')
  /** Somebody went back while it was open. */
  let leaving = $state(false)
  let held = $state<Held>({ ctrl: false, alt: false })
  let now = $state(Date.now())
  let began = $state(0)

  const over = $derived(error !== '' || (session !== undefined && isOver(session)))
  const runs = $derived(session?.state.is === 'running' || session?.state.is === 'trying')
  const other = $derived(visible(name) || say.shell.title(''))
  const why = $derived.by(() => {
    if (error) return error
    if (!session) return ''
    if (session.can_relay) return say.problems.no_direct_path?.join('. ') ?? ''
    if (session.state.is === 'failed') return visible(session.state.error.message)
    if (session.state.is === 'declined') return say.shell.declined
    return say.shell[session.end ?? 'left']
  })
  const wait = $derived.by((): [string, string] => {
    if (session?.state.is === 'asking') return [say.shell.waiting(other), say.shell.waitingNote]
    return [say.shell.looking, say.wait.callingNote]
  })
  const lasted = $derived.by(() => {
    const seconds = began ? Math.max(0, Math.floor((now - began) / 1000)) : 0
    const two = (it: number) => String(it).padStart(2, '0')
    const hours = Math.floor(seconds / 3600)
    return `${hours ? `${hours}:` : ''}${two(Math.floor((seconds % 3600) / 60))}:${two(seconds % 60)}`
  })

  $effect(() => {
    if (!runs || began) return
    began = Date.now()
    screen?.focus()
  })
  $effect(() => {
    if (!runs) return
    const timer = setInterval(() => (now = Date.now()), 1000)
    return () => clearInterval(timer)
  })
  $effect(() => {
    if (over) leaving = false
  })

  const send = (keys: string) => void terminal.type(keys).catch(() => {})
  /** Like `send`, for what was typed with the keyboard. */
  function type(keys: string) {
    if (!keys) return
    const alone = !held.ctrl && !held.alt
    send(combined(keys, held))
    held = { ctrl: false, alt: false }
    // A word that is complete must not be changed any more.
    if (!alone || keys.includes('\r')) forget()
  }

  // A keyboard on the screen composes words, and the terminal would hear of
  // each one only when it is complete. So what it does is taken from the field
  // that it writes into, before the terminal sees it.
  let written = ''
  let soft = true
  function forget() {
    written = ''
    if (screen?.textarea) screen.textarea.value = ''
  }
  function wrote(event: Event) {
    if (event.target !== screen?.textarea) return
    event.stopImmediatePropagation()
    if (event.type !== 'input') return
    if (soft) type(changed(written, screen!.textarea!.value))
    // Empty again if it was a complete line.
    written = screen!.textarea!.value
    if (written.length > 200) forget()
  }
  const composing = ['input', 'compositionstart', 'compositionupdate', 'compositionend']

  function press(key: Key) {
    if (key.held) held[key.held] = !held[key.held]
    else {
      send(tapped(key, screen?.modes.applicationCursorKeysMode ?? false, held))
      held = { ctrl: false, alt: false }
      forget()
    }
  }

  // What is typed goes to the terminal. If nothing has the focus, Android gives
  // it to the first button when a key is pressed, and that one ends the
  // terminal: a space would be enough. Somebody who goes there with Tab means it.
  let moved = false
  function keyed(event: KeyboardEvent) {
    if (!runs || leaving || place.contains(event.target as Node)) return void (moved = false)
    if (event.key === 'Tab') return void (moved = true)
    const plain = !event.ctrlKey && !event.altKey && !event.metaKey
    const keys = event.key === 'Enter' ? '\r' : event.key.length === 1 ? event.key : ''
    if (moved || !plain || !keys) return
    event.preventDefault()
    type(keys)
    screen?.focus()
  }

  // Android can move the focus from the terminal to the first button when the web
  // view gets the focus itself. For a moment nothing has it then. Only a finger
  // and Tab do that on purpose, and in the terminal Tab is a key like others.
  function strayed(event: FocusEvent) {
    const [from, to] = [event.relatedTarget as Node | null, event.target as Element]
    if (!runs || leaving || moved || place.contains(to) || to.matches(':active')) return
    if (from && !place.contains(from)) return
    screen?.focus()
  }

  // Going back ends a terminal, and a swipe is quickly made. So this page has
  // two entries in the history, and the first way back only asks.
  let closing = false
  function close() {
    closing = true
    void terminal.close()
  }
  /** The page that takes the place of this one. */
  let next = ''
  async function relay() {
    try {
      const page = await terminal.relay()
      if (!page) return
      next = `/${page}`
      // Back to the first entry, so that this page leaves none behind.
      history.back()
    } catch (thrown) {
      error = problem(thrown).message
    }
  }
  function popped() {
    if (next) return location.replace(next)
    if (closing || over) return history.back()
    history.pushState(null, '')
    leaving = true
  }

  onMount(() => {
    for (const it of composing) place.addEventListener(it, wrote, true)
    history.pushState(null, '')
    const unwatch = watchTextSize()
    const scale = Number(document.documentElement.style.getPropertyValue('--s')) || 1
    const it = (screen = new Terminal({
      fontFamily: "'Punch Code', Consolas, Menlo, 'Courier New', monospace",
      // The page enlarges text by itself, except here: this program measures
      // its characters in another way.
      fontSize: Math.round(14 * Math.min(scale, 1.6)),
      scrollback: 5000,
      screenReaderMode: true,
      theme: { background: '#000000', foreground: '#f0ece4' },
    }))
    const fit = new FitAddon()
    it.loadAddon(fit)
    let shown: ResizeObserver | undefined
    // Characters are measured once, so the font has to be there first.
    void document.fonts.load("14px 'Punch Code'").then(async () => {
      it.open(place)
      fit.fit()
      it.onData((keys) => (isReply(keys) ? send(keys) : type(keys)))
      // 229 is what every key of a keyboard on the screen says.
      it.attachCustomKeyEventHandler((event) => {
        soft = event.type === 'keyup' || event.keyCode === 229
        return event.keyCode !== 229
      })
      it.onResize(({ cols, rows }) => void terminal.resize(cols, rows).catch(() => {}))
      shown = new ResizeObserver(() => fit.fit())
      shown.observe(place)
      try {
        const peer = await terminal.start(it.cols, it.rows, (from) => {
          if (from.is === 'session') session = from.session
          else it.write(from.text, () => void terminal.shown(bytes(from.text)).catch(() => {}))
        })
        name = peer.name
      } catch (thrown) {
        error = problem(thrown).message
      }
    })
    return () => {
      unwatch()
      shown?.disconnect()
      it.dispose()
    }
  })
</script>

<svelte:window onpopstate={popped} onkeydowncapture={keyed} onfocusin={strayed} />

<main>
  <h1 class="sr" tabindex="-1">{say.shell.title(other)}</h1>
  <div class="live">
    <span class="pulse"></span>
    <div class="g">
      <p class="b name">{other}</p>
      <p class="n">{say.shell.running(lasted)}{session && connection(session) ? `, ${connection(session)}` : ''}</p>
    </div>
    <button class="btn warn s" onclick={close}>{say.stop}</button>
  </div>
  <div class="screen" role="group" aria-label={say.shell.screen} bind:this={place}></div>
  <div class="keys" role="toolbar" aria-label={say.shell.keys}>
    {#each KEYS as key (key.name)}
      <!-- The keyboard of the phone has to stay open. -->
      <button
        aria-label={key.label} aria-pressed={key.held ? held[key.held] : undefined}
        onpointerdown={(event) => event.preventDefault()} onmousedown={(event) => event.preventDefault()} onclick={() => press(key)}>
        {#if key.icon}<Icon name={key.icon} size={20} weight={2} />{:else}{key.name}{/if}
      </button>
    {/each}
  </div>

  {#if over}
    <div class="cover">
      <div class="top root"><h2 class="h">{say.shell.ended}</h2></div>
      <div class="scroll">
        <div class="stack">
          <Problem title={other} text={why} />
          {#if session?.can_relay}
            <button class="btn s" onclick={relay}>{say.relay.once}</button>
            <p class="n t2">{say.relay.note}</p>
          {/if}
          <p class="t2">{say.shell.history}</p>
        </div>
      </div>
      <div class="foot"><button class="btn p" onclick={close}>{say.finished}</button></div>
    </div>
  {:else if !runs}
    <div class="cover">
      <div class="top root"><h2 class="h">{wait[0]}</h2></div>
      <div class="scroll">
        <div class="center stack">
          <div style="width:100%" role="progressbar" aria-label={wait[0]}><Wall how={session?.state.is === 'asking' ? 'ask' : 'look'} mine="circle" theirs="square" /></div>
          <p class="t2" role="status">{wait[1]}</p>
        </div>
      </div>
      <div class="foot"><button class="btn" onclick={close}>{say.shell.cancel}</button></div>
    </div>
  {/if}
  {#if leaving && !over}
    <div class="sheet" role="alertdialog" aria-modal="true" aria-labelledby="leave">
      <div class="in">
        <div class="scroll stack">
          <!-- svelte-ignore a11y_autofocus -->
          <h2 class="h" id="leave" tabindex="-1" autofocus>{say.shell.leave}</h2>
          <p>{say.shell.leaveNote}</p>
        </div>
        <div class="foot two">
          <button class="btn p" onclick={() => { leaving = false; screen?.focus() }}>{say.shell.stay}</button>
          <button class="btn warn" onclick={close}>{say.shell.end}</button>
        </div>
      </div>
    </div>
  {/if}
</main>

<style>
  .live { display: flex; align-items: center; gap: 10px; background: var(--card); color: var(--warn); border-radius: 26px; margin: 8px 12px; padding: 4px 4px 4px 16px; flex: none; }
  /* Large text goes to the terminal first. */
  .live p, .live .btn { font-size: calc(.9375rem * min(var(--s), 1.4) / var(--s)); }
  .live .g { flex: 1; min-width: 0; }
  .pulse { width: 10px; height: 10px; border-radius: 5px; background: var(--warn); flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: .35; } }
  .screen { flex: 1; min-height: 0; overflow: hidden; padding: 4px 8px; background: #000; -webkit-text-size-adjust: 100%; text-size-adjust: 100%; }
  .keys { flex: none; display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; padding: 4px 3px 6px; }
  .keys button { min-height: 48px; border-radius: 12px; background: var(--card); text-align: center; font-size: calc(.875rem * min(var(--s), 1.05) / var(--s)); font-weight: 700; touch-action: manipulation; }
  .keys button :global(svg) { margin: auto; }
  .keys button[aria-pressed='true'], .keys button:active { background: var(--text); color: var(--bg); }
  .cover { position: absolute; inset: 0; background: var(--bg); display: flex; flex-direction: column; z-index: 3; }
  @media (prefers-reduced-motion: reduce) { .pulse { animation: none; } }
</style>
