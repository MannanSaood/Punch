<script lang="ts">
  // What another device does on this computer. It can only be watched: no key
  // goes anywhere, and answers of the emulator are thrown away.
  import type { Terminal } from '@xterm/xterm'
  import '@xterm/xterm/css/xterm.css'
  import { onMount } from 'svelte'
  import { askRemove, stopTerminals, watched } from '../../shared/api.ts'
  import { connection } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import Name from '../Name.svelte'
  import { duration, who } from '../words.ts'

  let { session, now }: { session: Session; now: number } = $props()
  const desk = useDesk()
  let place: HTMLDivElement

  onMount(() => {
    let screen: Terminal | undefined
    let gone = false
    // Loaded only here, because few people ever need it.
    void Promise.all([
      import('@xterm/xterm'), import('@xterm/addon-fit'), document.fonts.load("14px 'Punch Code'"),
    ]).then(async ([{ Terminal }, { FitAddon }]) => {
      if (gone) return
      screen = new Terminal({
        disableStdin: true, cursorInactiveStyle: 'none', screenReaderMode: true, scrollback: 5000, fontSize: 14,
        fontFamily: "'Punch Code', Consolas, Menlo, 'Courier New', monospace",
        theme: { background: '#080808', foreground: '#f0ece4' },
      })
      const fit = new FitAddon()
      screen.loadAddon(fit)
      // Every key keeps its usual meaning here. A terminal would keep Tab.
      screen.attachCustomKeyEventHandler((event) => event.shiftKey && event.key.startsWith('Page'))
      screen.open(place)
      fit.fit()
      // New text may arrive while the old one is being read. It comes after it.
      const waiting: string[] = []
      let read = false
      desk.punch.onwatched = (text) => (read ? screen!.write(text) : waiting.push(text))
      const before = await desk.run(watched)
      const all = before ?? ''
      // The first of them may be part of what was read already.
      let known = waiting.length
      while (!all.endsWith(waiting.slice(0, known).join(''))) known -= 1
      screen.write(all + waiting.slice(known).join(''))
      read = true
    })
    return () => {
      gone = true
      desk.punch.onwatched = () => {}
      screen?.dispose()
    }
  })

  async function remove() {
    const device = session.peer?.id
    await desk.run(stopTerminals)
    if (device) await desk.run(() => askRemove(device))
    await desk.run(() => desk.punch.loadDevices())
  }
</script>

<h1 id="title" tabindex="-1">{#if session.peer}<Name text={session.peer.name} />{:else}Somebody{/if} is using this computer</h1>
<div class="watch fill">
  <p class="note">You are watching. Typing here does nothing. Lines may break elsewhere than on the other device.</p>
  <div class="screen" bind:this={place} role="region" aria-label="What {who(session)} sees and types"></div>
</div>
<div class="below">
<dl>
  <dt>Connection</dt><dd>{connection(session)}</dd>
  <dt>Connected for</dt><dd>{duration((now - Date.parse(session.since)) / 1000)}</dd>
  {#if desk.here}<dt>Ends by itself</dt><dd>After {desk.here.idle_minutes} minutes without use, or {desk.here.max_minutes} minutes in total</dd>{/if}
</dl>
<div class="buttons">
  <button class="warn" onclick={() => desk.run(stopTerminals)}><Icon name="stop" />Stop now</button>
  {#if session.peer?.id}<button class="warn" onclick={remove}>Stop and remove device</button>{/if}
</div>
</div>

<style>
  .below { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 1rem 2rem; }
  .watch { flex: 1 0 auto; background: var(--bg); border: 2px solid var(--warn); border-radius: 1.25rem; overflow: clip; display: flex; flex-direction: column; }
  .watch p { padding: 0.5rem 1rem; }
  .screen { flex: 1 0 18rem; height: 18rem; padding: 0.25rem 0.75rem 0.5rem; }
  .screen:focus-within { outline: 2px solid var(--text); outline-offset: -2px; }
</style>
