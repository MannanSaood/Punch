<script lang="ts">
  // What the pages have in common that control another computer: who it is, how
  // long, and what to say before and after. Nothing else from other devices
  // appears in them, because a script there could do everything.
  import './style.css'
  import { onMount, type Snippet } from 'svelte'
  import { problem } from '../shared/api.ts'
  import { connection, isOver, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import Wall from '../shared/alive/Wall.svelte'
  import Problem from './Problem.svelte'
  import { watchTextSize } from './size.ts'
  import { say } from './text.ts'

  type Props = {
    words: typeof say.shell | typeof say.remote
    way: { relay: () => Promise<string | null>; close: () => Promise<void> }
    name: string
    session: Session | undefined
    error: string
    /** Somebody went back while it was open. */
    leaving: boolean
    stay?: () => void
    /** Only who it is, and not how long. */
    calm?: boolean
    children: Snippet
  }
  let { words, way, name, session, error = $bindable(), leaving = $bindable(), stay, calm = false, children }: Props = $props()
  let now = $state(Date.now())
  let began = $state(0)

  const over = $derived(error !== '' || (session !== undefined && isOver(session)))
  const runs = $derived(session?.state.is === 'running' || session?.state.is === 'trying')
  const other = $derived(visible(name) || words.title(''))
  const why = $derived.by(() => {
    if (error) return error
    if (!session) return ''
    if (session.can_relay) return say.problems.no_direct_path?.join('. ') ?? ''
    if (session.state.is === 'failed') return visible(session.state.error.message)
    if (session.state.is === 'declined') return words.declined
    return words[session.end ?? 'left']
  })
  const wait = $derived.by((): [string, string] => {
    if (session?.state.is === 'asking') return [words.waiting(other), words.waitingNote]
    return [words.looking, say.wait.callingNote]
  })
  const lasted = $derived.by(() => {
    const seconds = began ? Math.max(0, Math.floor((now - began) / 1000)) : 0
    const two = (it: number) => String(it).padStart(2, '0')
    const hours = Math.floor(seconds / 3600)
    return `${hours ? `${hours}:` : ''}${two(Math.floor((seconds % 3600) / 60))}:${two(seconds % 60)}`
  })
  $effect(() => {
    if (!runs) return
    began ||= Date.now()
    const timer = setInterval(() => (now = Date.now()), 1000)
    return () => clearInterval(timer)
  })
  $effect(() => {
    if (over) leaving = false
  })

  // Going back ends it, and a swipe is quickly made. So this page has two
  // entries in the history, and the first way back only asks.
  let closing = false
  function close() {
    closing = true
    void way.close()
  }
  /** The page that takes the place of this one. */
  let next = ''
  async function relay() {
    try {
      const page = await way.relay()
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
    history.pushState(null, '')
    return watchTextSize()
  })
</script>

<svelte:window onpopstate={popped} />

<main>
  <h1 class="sr" tabindex="-1">{words.title(other)}</h1>
  <div class={['live', { calm }]}>
    <span class="pulse"></span>
    <div class="g">
      <p class="b name">{other}</p>
      <p class={calm && session?.connection !== 'relay' ? 'sr' : 'n'}>{words.running(lasted)}{session && connection(session) ? `, ${connection(session)}` : ''}</p>
    </div>
    <button class="btn warn s" onclick={close}>{say.stop}</button>
  </div>
  {@render children()}

  {#if over}
    <div class="cover">
      <div class="top root"><h2 class="h">{words.ended}</h2></div>
      <div class="scroll">
        <div class="stack">
          <Problem title={other} text={why} />
          {#if session?.can_relay}
            <button class="btn s" onclick={relay}>{say.relay.once}</button>
            <p class="n t2">{say.relay.note}</p>
          {/if}
          <p class="t2">{words.history}</p>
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
      <div class="foot"><button class="btn" onclick={close}>{words.cancel}</button></div>
    </div>
  {/if}
  {#if leaving && !over}
    <div class="sheet" role="alertdialog" aria-modal="true" aria-labelledby="leave">
      <div class="in">
        <div class="scroll stack">
          <!-- svelte-ignore a11y_autofocus -->
          <h2 class="h" id="leave" tabindex="-1" autofocus>{words.leave}</h2>
          <p>{words.leaveNote}</p>
        </div>
        <div class="foot two">
          <button class="btn p" onclick={() => { leaving = false; stay?.() }}>{words.stay}</button>
          <button class="btn warn" onclick={close}>{words.end}</button>
        </div>
      </div>
    </div>
  {/if}
</main>

<style>
  .live { display: flex; align-items: center; gap: 10px; background: var(--card); color: var(--warn); border-radius: 26px; margin: 8px 12px; padding: 4px 4px 4px 16px; flex: none; }
  .calm { background: none; padding: 4px 2px 4px 10px; margin-bottom: 0; }
  .calm .name { color: var(--text); font: 700 calc(1.25rem * min(var(--s), 1.4) / var(--s))/1.25 var(--display); }
  .calm .btn { background: var(--raised); color: var(--text); }
  /* Large text goes to what is below first. */
  .live p, .live .btn { font-size: calc(.9375rem * min(var(--s), 1.4) / var(--s)); }
  .live .g { flex: 1; min-width: 0; }
  .pulse { width: 10px; height: 10px; border-radius: 5px; background: var(--warn); flex: none; animation: pulse 1.6s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: .35; } }
  .cover { position: absolute; inset: 0; background: var(--bg); display: flex; flex-direction: column; z-index: 3; }
  @media (prefers-reduced-motion: reduce) { .pulse { animation: none; } }
</style>
