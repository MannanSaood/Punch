<script lang="ts">
  // One terminal of another computer. What it shows was filtered in Rust: no
  // links, no clipboard, no title. Nothing else from other devices appears
  // here, because a script in this page could type.
  import { FitAddon } from '@xterm/addon-fit'
  import { Terminal } from '@xterm/xterm'
  import { onMount } from 'svelte'
  import { problem, terminal } from './api.ts'
  import { bytes, connection, isOver, visible } from './format.ts'
  import type { Session } from './types.ts'

  let place: HTMLDivElement
  let button: HTMLButtonElement
  let name = $state('')
  let session = $state<Session>()
  let error = $state('')

  const ends: Record<string, string> = {
    exited: 'The shell ended.',
    left: 'You left.',
    idle: 'Nothing was typed for too long.',
    time_up: 'The time was up.',
    stopped: 'Someone at the computer stopped it.',
    revoked: 'This device may no longer do this.',
    failed: 'Something went wrong there.',
  }
  const status = $derived.by(() => {
    if (error) return error
    if (!session) return 'Starting'
    const state = session.state
    if (state.is === 'calling') return 'Looking for the computer'
    if (state.is === 'asking') return 'Someone there has to approve this'
    if (state.is === 'failed') return state.error.message
    if (state.is === 'declined') return 'It was declined there.'
    if (isOver(session)) return (session.end && ends[session.end]) || 'The session ended.'
    return connection(session)
  })

  /** Each page starts one terminal, so another page takes the place of this one. */
  async function relay() {
    try {
      const page = await terminal.relay()
      if (page) location.replace(`/${page}`)
    } catch (it) {
      error = problem(it).message
    }
  }

  onMount(() => {
    // The size of text that was chosen in the settings of the desktop app.
    const size = Number(localStorage.getItem('punch-text-size')) || 100
    const scale = Math.min(Math.max(size, 100), 200) / 100
    document.documentElement.style.fontSize = `${scale * 100}%`
    const screen = new Terminal({
      fontFamily: "'Punch Code', Consolas, Menlo, 'Courier New', monospace",
      fontSize: 14 * scale,
      scrollback: 5000,
      theme: { background: '#080808', foreground: '#f0ece4' },
    })
    // Everything goes to the other computer, Tab too. This is the way out.
    screen.attachCustomKeyEventHandler((event) => {
      if (event.key !== 'F6') return true
      if (event.type === 'keydown') button.focus()
      event.preventDefault()
      return false
    })
    const back = (event: KeyboardEvent) => {
      if (event.key !== 'F6' || event.defaultPrevented) return
      event.preventDefault()
      screen.focus()
    }
    addEventListener('keydown', back)
    const fit = new FitAddon()
    screen.loadAddon(fit)
    let shown: ResizeObserver | undefined
    // Characters are measured once, so the font has to be there first.
    void document.fonts.load("14px 'Punch Code'").then(async () => {
      screen.open(place)
      fit.fit()
      screen.onData((keys) => void terminal.type(keys).catch(() => {}))
      screen.onResize(({ cols, rows }) => void terminal.resize(cols, rows).catch(() => {}))
      shown = new ResizeObserver(() => fit.fit())
      shown.observe(place)
      screen.focus()
      try {
        const peer = await terminal.start(screen.cols, screen.rows, (it) => {
          if (it.is === 'session') session = it.session
          else screen.write(it.text, () => void terminal.shown(bytes(it.text)).catch(() => {}))
        })
        name = peer.name
      } catch (it) {
        error = problem(it).message
      }
    })
    return () => {
      removeEventListener('keydown', back)
      shown?.disconnect()
      screen.dispose()
    }
  })
</script>

<main>
  <header>
    <b class="name">{visible(name)}</b>
    <span class="note" role="status">{status}</span>
    <span class="note keys">F6: to this bar and back</span>
    {#if session?.can_relay}<button onclick={relay}>Use the relay once</button>{/if}
    <button bind:this={button} onclick={() => terminal.close()}>{session && isOver(session) ? 'Close' : 'End'}</button>
  </header>
  <div class="screen" bind:this={place}></div>
</main>

<style>
  main { height: 100dvh; display: flex; flex-direction: column; padding: env(safe-area-inset-top) 0 env(safe-area-inset-bottom); }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; padding: 0.5rem 0.75rem; border-bottom: 1px solid var(--line); }
  .keys { margin-left: auto; }
  /* A phone has no such key. */
  @media (pointer: coarse) { .keys { visibility: hidden; } }
  .screen { flex: 1; min-height: 0; padding: 0.25rem; }
</style>
