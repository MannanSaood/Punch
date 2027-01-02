<script lang="ts">
  // The screen of a phone. It fills the window, and the mouse is a finger on it.
  // Closing the window ends it.
  import { onMount } from 'svelte'
  import Shape from '../../shared/alive/Shape.svelte'
  import { phone, problem } from '../../shared/api.ts'
  import { isOver, visible } from '../../shared/format.ts'
  import type { PhoneInput, PhoneKey, Session } from '../../shared/types.ts'
  import '../desktop.css'
  import Icon from '../Icon.svelte'
  import type { IconName } from '../icons.ts'
  import '../scale.ts'
  import { sentence } from '../words.ts'
  import { canHear } from './can.ts'
  import { Film } from './film.ts'
  import { keyOf, spot, typed, Wheel } from './finger.ts'
  import { Sound } from './sound.ts'

  let session = $state.raw<Session>()
  let name = $state('')
  let said = $state('')
  let canvas = $state<HTMLCanvasElement>()
  let keys = $state<HTMLTextAreaElement>()
  let size = $state({ width: 0, height: 0 })
  let [wide, high] = $state([0, 0])
  // As large as it fits, in its own shape.
  const scale = $derived(size.width ? Math.min(wide / size.width, high / size.height) : 0)
  const over = $derived(!!said || (session ? isOver(session) : false))
  const shows = $derived(!over && session?.state.is === 'running')

  let film: Film | undefined
  let sound: Sound | undefined
  const end = () => {
    film?.end()
    sound?.end()
    film = sound = undefined
  }
  /** Goes up when everything from before is not wanted any more. */
  let turn = 0
  /** In front of what is not a picture. */
  const SOUND = 2

  async function start() {
    const mine = ++turn
    end()
    ;[session, said, size] = [undefined, '', { width: 0, height: 0 }]
    try {
      const peer = await phone.start(
        (it) => mine === turn && (session = it),
        async (picture) => {
          if (mine !== turn || !shows) return
          if (new Uint8Array(picture, 0, 1)[0] === SOUND) {
            if (canHear()) (sound ??= new Sound()).add(new Uint8Array(picture, 1))
            return
          }
          // The canvas is there from the start of the session.
          film ??= canvas && new Film(canvas, (width, height) => width === size.width && height === size.height || (size = { width, height }), () => void phone.whole().catch(() => {}))
          await film?.add(picture)
          await phone.seen().catch(() => {})
        },
      )
      name = visible(peer.name)
      document.title = name
    } catch (error) {
      if (mine === turn) said = sentence(problem(error).message)
    }
  }
  onMount(() => {
    void start()
    return end
  })
  $effect(() => {
    if (shows) keys?.focus()
    else end()
  })

  const act = (...all: PhoneInput[]) => {
    for (const it of all) void phone.act(it).catch(() => {})
  }
  const press = (key: PhoneKey) => act({ do: 'key', key })
  const box = () => canvas!.getBoundingClientRect()
  const touch = (phase: 'down' | 'move' | 'up', event: PointerEvent) => act({ do: 'touch', phase, ...spot(box(), event.clientX, event.clientY) })
  const wheel = new Wheel(act)
  let held = false

  function down(event: PointerEvent) {
    // The keyboard belongs to the phone from now on.
    event.preventDefault()
    keys?.focus()
    if (event.button === 2) return press('back')
    if (event.button !== 0) return
    wheel.stop(box())
    held = true
    canvas!.setPointerCapture(event.pointerId)
    touch('down', event)
  }
  function up(event: PointerEvent) {
    if (held) touch('up', event)
    held = false
  }
  function turned(event: WheelEvent) {
    event.preventDefault()
    if (held) return
    const line = event.deltaMode ? 30 : 0.6
    wheel.turn(box(), event.clientX, event.clientY, { x: event.deltaX * line, y: event.deltaY * line })
  }

  // Only to whoever tries it.
  let cannot = $state(false)
  let hides: ReturnType<typeof setTimeout>
  function write(...all: PhoneInput[]) {
    if (session?.types || !session?.touches) return act(...all)
    cannot = true
    clearTimeout(hides)
    hides = setTimeout(() => (cannot = false), 4000)
  }

  function written() {
    write(...typed(keys!.value))
    keys!.value = ''
  }
  function pressed(event: KeyboardEvent) {
    const key = keyOf(event.key)
    // While a letter is put together, these belong to that.
    if (!key || event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return
    event.preventDefault()
    if (key === 'back') press(key)
    else write({ do: 'key', key })
  }

  const ended = $derived.by(() => {
    if (said) return said
    if (session?.state.is === 'declined') return 'Nobody said yes there.'
    if (session?.state.is === 'failed') return sentence(session.state.error.message)
    return session?.end === 'idle' || session?.end === 'time_up' ? 'It was not used for a while.' : session?.end === 'failed' ? 'The phone cannot show its screen.' : 'It was ended.'
  })
  const buttons: [PhoneKey, IconName, string][] = [['back', 'back', 'Back'], ['home', 'circle', 'Home'], ['recents', 'stop', 'Recent apps']]
</script>

{#if shows}
  <main class="shows">
    <h1 class="sr">{name}</h1>
    <div class="place" bind:clientWidth={wide} bind:clientHeight={high}>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <canvas bind:this={canvas} style:width="{size.width * scale}px" style:height="{size.height * scale}px"
        onpointerdown={down} onpointermove={(event) => held && touch('move', event)} onpointerup={up} onpointercancel={up}
        onwheel={turned} oncontextmenu={(event) => event.preventDefault()}></canvas>
      <textarea bind:this={keys} aria-label="Type on the phone" autocomplete="off" autocapitalize="off" spellcheck="false"
        onkeydown={pressed} oninput={(event) => (event as unknown as InputEvent).isComposing || written()} oncompositionend={written}></textarea>
      {#if session?.paused}<p class="over" role="status">Answer on the phone</p>
      {:else if cannot}<p class="over" role="status">Typing needs Android 13. Use the keyboard on the phone's screen.</p>{/if}
    </div>
    {#if session?.touches}
      <div class="bar">
        {#each buttons as [key, icon, label] (key)}
          <button class="square" aria-label={label} title={label} onclick={(event) => { press(key); if (event.detail) keys?.focus() }}><Icon name={icon} /></button>
        {/each}
      </div>
    {:else}<p class="note" role="status">You can only look. Punch on the phone says why.</p>{/if}
  </main>
{:else}
  <main>
    <Shape turns={over ? undefined : ['circle', 'flower', 'clover']} is="circle" each={1.2} size={11} look="soft"><Icon name="phone" /></Shape>
    <h1>{name || 'Phone'}</h1>
    {#if over}
      <p class="lead" role="status">{ended}</p>
      <div class="buttons"><button class="main" onclick={start}>Try again</button></div>
    {:else}
      <p class="lead" role="status">{session?.state.is === 'asking' ? 'Say yes on the phone. Android asks after that as well.' : 'Looking for it'}</p>
    {/if}
  </main>
{/if}

<style>
  main { --unit: min(1rem, 5.5vmin); height: 100%; overflow: auto; padding: 2rem 1.5rem; display: grid; grid-template-columns: minmax(0, 1fr); justify-items: center; align-content: safe center; gap: 1rem; text-align: center; }
  h1 { overflow-wrap: anywhere; }
  .lead { max-width: 20rem; text-wrap: balance; }
  .buttons { justify-content: center; margin-top: 0.5rem; }
  .buttons > button { min-height: 3rem; padding-inline: 1.5rem; border-radius: 1.5rem; }
  .shows { padding: 0.75rem; gap: 0.5rem; overflow: hidden; align-content: stretch; grid-template-rows: minmax(0, 1fr) auto; }
  .place { position: relative; width: 100%; height: 100%; min-height: 0; overflow: hidden; display: grid; place-items: center; }
  canvas { border-radius: 1.25rem; touch-action: none; }
  textarea { position: absolute; inset: auto auto 0 0; width: 1px; height: 1px; min-height: 0; padding: 0; border: 0; opacity: 0; resize: none; }
  .place:has(textarea:focus-visible) canvas { box-shadow: 0 0 0 2px var(--line); }
  .over { position: absolute; inset: auto 0 1rem; margin: auto; width: fit-content; max-width: 90%; padding: 0.75rem 1.25rem; border-radius: 1.5rem; background: var(--text); color: var(--bg); }
  .bar { display: flex; gap: min(1.5rem, 6vw); justify-content: center; }
</style>
