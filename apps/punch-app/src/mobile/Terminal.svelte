<script lang="ts">
  // One terminal of a computer, on a page of its own. What it shows was
  // filtered in Rust: no links, no clipboard, no title. Nothing else from other
  // devices appears here, because a script in this page could type.
  import { FitAddon } from '@xterm/addon-fit'
  import { Terminal } from '@xterm/xterm'
  import { onMount } from 'svelte'
  import { problem, terminal } from '../shared/api.ts'
  import { bytes } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import Control from './Control.svelte'
  import Icon from './Icon.svelte'
  import { changed, combined, isReply, KEYS, tapped, type Held, type Key } from './keys.ts'
  import { say } from './text.ts'

  let place: HTMLDivElement
  let screen: Terminal | undefined
  let name = $state('')
  let session = $state<Session>()
  let error = $state('')
  /** Somebody went back while it was open. */
  let leaving = $state(false)
  let held = $state<Held>({ ctrl: false, alt: false })

  const runs = $derived(session?.state.is === 'running' || session?.state.is === 'trying')
  let began = false
  $effect(() => {
    if (!runs || began) return
    began = true
    screen?.focus()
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

  onMount(() => {
    for (const it of composing) place.addEventListener(it, wrote, true)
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
      shown?.disconnect()
      it.dispose()
    }
  })
</script>

<svelte:window onkeydowncapture={keyed} onfocusin={strayed} />

<Control words={say.shell} way={terminal} {name} {session} bind:error bind:leaving stay={() => screen?.focus()}>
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
</Control>

<style>
  .screen { flex: 1; min-height: 0; overflow: hidden; padding: 4px 8px; background: #000; -webkit-text-size-adjust: 100%; text-size-adjust: 100%; }
  .keys { flex: none; display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; padding: 4px 3px 6px; }
  .keys button { min-height: 48px; border-radius: 12px; background: var(--card); text-align: center; font-size: calc(.875rem * min(var(--s), 1.05) / var(--s)); font-weight: 700; touch-action: manipulation; }
  .keys button :global(svg) { margin: auto; }
  .keys button[aria-pressed='true'], .keys button:active { background: var(--text); color: var(--bg); }
</style>
