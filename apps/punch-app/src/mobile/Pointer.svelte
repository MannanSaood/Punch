<script lang="ts">
  // The pointer and the keyboard of a computer, on a page of its own.
  import { onMount } from 'svelte'
  import { pointer, problem } from '../shared/api.ts'
  import type { Action, Key, Session } from '../shared/types.ts'
  import { feel, feelWith } from '../shared/alive/feel.ts'
  import Dots from '../shared/alive/Dots.svelte'
  import Control from './Control.svelte'
  import Icon, { type IconName } from './Icon.svelte'
  import { changed } from './keys.ts'
  import { say } from './text.ts'
  import { feels, Hands, Touch, typed } from './touch.ts'

  let name = $state('')
  let session = $state<Session>()
  let error = $state('')
  let leaving = $state(false)
  let used = $state(false)
  let writes = $state(false)
  let field = $state<HTMLInputElement>()
  const paused = $derived(session?.paused ?? false)

  const hands = new Hands((action) => pointer.act(action))
  feelWith(pointer.feel)
  const touch = new Touch()
  let dots = $state<Dots>()
  type Finger = (id: number, x: number, y: number, time: number) => Action[]
  const finger = (what: Finger, seen: (id: number, x: number, y: number, clicks: boolean) => void) => (event: PointerEvent & { currentTarget: HTMLElement }) => {
    used = true
    const actions = what(event.pointerId, event.clientX, event.clientY, event.timeStamp)
    hands.do(...actions)
    const felt = feels(actions)
    if (felt) feel(felt === 'tick' ? 'scrolling' : 'touchpad', felt)
    const place = event.currentTarget.getBoundingClientRect()
    seen(event.pointerId, event.clientX - place.x, event.clientY - place.y, actions.some((it) => it.do === 'press'))
  }
  const down = finger((id, x, y, time) => touch.down(id, x, y, time), (id, x, y) => dots?.touch(id, x, y))
  const move = finger((id, x, y, time) => touch.move(id, x, y, time), (id, x, y) => dots?.touch(id, x, y))
  const up = finger((id, _x, _y, time) => touch.up(id, time), (id, x, y, clicks) => {
    dots?.lift(id)
    if (clicks) dots?.ring(x, y)
  })

  // What the field says now, compared with what it said before.
  let written = ''
  function wrote(event: Event) {
    hands.do(...typed(changed(written, field!.value)))
    written = field!.value
    if (written.length > 200 && !(event as InputEvent).isComposing) empty()
  }
  function empty() {
    written = ''
    if (field) field.value = ''
  }
  function press(key: Key) {
    hands.do({ do: 'key', key })
    // They go somewhere else there, so the words before are complete.
    if (key !== 'backspace') empty()
  }
  function pressed(event: KeyboardEvent) {
    if (event.isComposing || event.keyCode === 229) return
    if (event.key === 'Enter') press('enter')
    else if (event.key === 'Backspace' && !field!.value) press('backspace')
    else return
    event.preventDefault()
  }
  /** Some keyboards of phones do not say which key it was. */
  function deletes(event: InputEvent) {
    if (event.inputType !== 'deleteContentBackward' || field!.value) return
    press('backspace')
    event.preventDefault()
  }

  // Buttons that somebody still holds while they go away.
  const held = new Set<'left' | 'right'>()
  function hold(button: 'left' | 'right') {
    held.add(button)
    feel('touchpad', 'press')
    hands.do({ do: 'press', button })
  }
  function release(...all: ('left' | 'right')[]) {
    for (const button of all) if (held.delete(button)) {
      feel('touchpad', 'release')
      hands.do({ do: 'release', button })
    }
  }

  // A keyboard that is connected to the phone writes there, and must not press
  // "Stop". Somebody who goes there with Tab means it.
  let moved = false
  function keyed(event: KeyboardEvent) {
    if (session?.state.is !== 'running' || leaving || event.target === field) return void (moved = false)
    if (event.key === 'Tab') return void (moved = true)
    if (moved || event.ctrlKey || event.altKey || event.metaKey) return
    if (event.key === 'Enter') hands.do({ do: 'key', key: 'enter' })
    else if (event.key.length === 1) hands.do({ do: 'type', text: event.key })
    else return
    event.preventDefault()
  }
  const keys: [Key, IconName | undefined][] = [['escape', undefined], ['tab', undefined], ['left', 'left'], ['up', 'up'], ['down', 'down'], ['right', 'right'], ['enter', undefined]]

  onMount(() => {
    pointer.start((it) => (session = it)).then(
      (peer) => (name = peer.name),
      (thrown) => (error = problem(thrown).message),
    )
  })
</script>

<svelte:window onkeydowncapture={keyed} onpointerdown={() => (moved = false)} />

{#snippet click(button: 'left' | 'right')}
  <button
    onpointerdown={(event) => { event.currentTarget.setPointerCapture(event.pointerId); hold(button) }}
    onpointerup={() => release(button)} onpointercancel={() => release(button)}
    onclick={(event) => event.detail || hands.do({ do: 'press', button }, { do: 'release', button })}>{say.remote.button[button]}</button>
{/snippet}

<Control calm words={say.remote} way={pointer} {name} {session} bind:error bind:leaving>
  <!-- Somebody who cannot see it has the keys below. -->
  <div
    class={['pad', { paused }]} role="application" aria-label={say.remote.pad}
    onpointerdown={(event) => { event.currentTarget.setPointerCapture(event.pointerId); down(event) }}
    onpointermove={(event) => event.currentTarget.hasPointerCapture(event.pointerId) && move(event)} onpointerup={up}
    onpointercancel={(event) => { dots?.lift(event.pointerId); hands.do(...touch.stop()) }}>
    <Dots bind:this={dots} invites={!used} quiet={paused} />
    {#if paused}<p class="b" role="status">{say.remote.paused}</p>
    {:else if !used}<p class="n t2 how">{say.remote.how}</p>{/if}
  </div>
  <div class="under">
    {#if writes}
      <div class="row">
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="field g" bind:this={field} autofocus aria-label={say.remote.field} placeholder={say.remote.field}
          autocomplete="off" autocapitalize="none" spellcheck="false" enterkeyhint="enter" oninput={wrote} onbeforeinput={deletes} onkeydown={pressed} />
        <button class="ib" aria-label={say.remote.fieldClose} onclick={() => { empty(); writes = false }}><Icon name="x" /></button>
      </div>
      <div class="keys" role="toolbar" aria-label={say.remote.keys}>
        {#each keys as [key, icon] (key)}
          <!-- The keyboard of the phone has to stay open. -->
          <button
            aria-label={say.remote.key[key]}
            onpointerdown={(event) => event.preventDefault()} onmousedown={(event) => event.preventDefault()} onclick={() => { feel('touchpad', 'press'); press(key) }}>
            {#if icon}<Icon name={icon} size={20} weight={2} />{:else}{say.remote.short[key]}{/if}
          </button>
        {/each}
      </div>
    {:else}
      <div class="bar">
        {@render click('left')}
        <button class="write" aria-label={say.remote.write} onclick={() => { release('left', 'right'); writes = true }}><Icon name="keyboard" /></button>
        {@render click('right')}
      </div>
    {/if}
  </div>
</Control>

<style>
  .pad { flex: 1; min-height: 96px; position: relative; display: grid; place-items: center; text-align: center; overflow: hidden; touch-action: none; user-select: none; -webkit-user-select: none; }
  /* The words stand in front of the dots. */
  .pad p { position: relative; max-width: min(20rem, 100% - 40px); padding: 6px 14px; border-radius: 18px; background: var(--bg); font-size: .9375rem; }
  .pad .how { align-self: end; margin-bottom: 12px; }
  .paused { color: var(--warn); }
  .under { flex: none; display: grid; gap: 8px; padding: 8px 12px 12px; }
  .row { gap: 8px; }
  /* Like the bar at the bottom of the first screen. */
  .bar { display: grid; grid-template-columns: 1fr 76px 1fr; gap: 4px; padding: 6px; border-radius: 34px; background: var(--card); }
  .bar button { min-height: 56px; display: grid; place-items: center; border-radius: 28px; font-weight: 600; touch-action: none; transition: border-radius .5s var(--spring), background .15s; }
  .bar button:active { background: var(--raised-2); border-radius: 18px; }
  .bar .write { background: var(--text); color: var(--bg); touch-action: manipulation; }
  .bar .write:active { background: var(--text); }
  .ib { background: var(--card); }
  .keys { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; }
  .keys button { min-height: 48px; border-radius: 12px; background: var(--card); text-align: center; font-size: calc(.8125rem * min(var(--s), 1.05) / var(--s)); font-weight: 700; touch-action: manipulation; }
  .keys button :global(svg) { margin: auto; }
  .keys button:active { background: var(--text); color: var(--bg); }
</style>
