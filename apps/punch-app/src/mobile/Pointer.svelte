<script lang="ts">
  // The pointer and the keyboard of a computer, on a page of its own.
  import { onMount } from 'svelte'
  import { pointer, problem } from '../shared/api.ts'
  import type { Action, Key, Session } from '../shared/types.ts'
  import Control from './Control.svelte'
  import Icon, { type IconName } from './Icon.svelte'
  import { changed } from './keys.ts'
  import MediaKeys from './MediaKeys.svelte'
  import { say } from './text.ts'
  import { Hands, Touch, typed } from './touch.ts'

  let name = $state('')
  let session = $state<Session>()
  let error = $state('')
  let leaving = $state(false)
  let used = $state(false)
  let writes = $state(false)
  let field = $state<HTMLInputElement>()
  const paused = $derived(session?.paused ?? false)

  const hands = new Hands((action) => pointer.act(action))
  const touch = new Touch()
  const finger = (what: (id: number, x: number, y: number, time: number) => Action[]) => (event: PointerEvent) => {
    used = true
    hands.do(...what(event.pointerId, event.clientX, event.clientY, event.timeStamp))
  }
  const down = finger((id, x, y, time) => touch.down(id, x, y, time))
  const move = finger((id, x, y, time) => touch.move(id, x, y, time))
  const up = finger((id, _x, _y, time) => touch.up(id, time))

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
    hands.do({ do: 'press', button })
  }
  function release(...all: ('left' | 'right')[]) {
    for (const button of all) if (held.delete(button)) hands.do({ do: 'release', button })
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

<Control words={say.remote} way={pointer} {name} {session} bind:error bind:leaving>
  <!-- Somebody who cannot see it has the keys below. -->
  <div
    class={['pad', { paused }]} role="application" aria-label={say.remote.pad}
    onpointerdown={(event) => { event.currentTarget.setPointerCapture(event.pointerId); down(event) }}
    onpointermove={move} onpointerup={up} onpointercancel={() => hands.do(...touch.stop())}>
    {#if paused}<p class="b" role="status">{say.remote.paused}</p>
    {:else if !used}<p class="n t2">{say.remote.how}</p>{/if}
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
            onpointerdown={(event) => event.preventDefault()} onmousedown={(event) => event.preventDefault()} onclick={() => press(key)}>
            {#if icon}<Icon name={icon} size={20} weight={2} />{:else}{say.remote.short[key]}{/if}
          </button>
        {/each}
      </div>
    {:else}
      <div class="row">
        {#each ['left', 'right'] as const as button (button)}
          <button
            class="btn s g" onpointerdown={(event) => { event.currentTarget.setPointerCapture(event.pointerId); hold(button) }}
            onpointerup={() => release(button)} onpointercancel={() => release(button)}
            onclick={(event) => event.detail || hands.do({ do: 'press', button }, { do: 'release', button })}>{say.remote.button[button]}</button>
        {/each}
        <button class="ib" aria-label={say.remote.write} onclick={() => { release('left', 'right'); writes = true }}><Icon name="keyboard" /></button>
      </div>
      <MediaKeys press={(key) => hands.do({ do: 'media', key })} />
    {/if}
  </div>
</Control>

<style>
  .pad { flex: 1; min-height: 96px; margin: 0 12px; padding: 20px; display: grid; place-items: center; text-align: center; overflow: auto; border-radius: 32px; background: var(--card); touch-action: none; user-select: none; -webkit-user-select: none; }
  .pad p { max-width: 22rem; font-size: .9375rem; }
  .paused { background: none; border: 2px solid var(--warn); color: var(--warn); }
  .under { flex: none; display: grid; gap: 8px; padding: 8px 12px 12px; }
  .row { gap: 8px; }
  .row .btn { touch-action: none; min-height: 52px; font-size: .9375rem; }
  .ib { background: var(--card); }
  .keys { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; }
  .keys button { min-height: 48px; border-radius: 12px; background: var(--card); text-align: center; font-size: calc(.8125rem * min(var(--s), 1.05) / var(--s)); font-weight: 700; touch-action: manipulation; }
  .keys button :global(svg) { margin: auto; }
  .keys button:active { background: var(--text); color: var(--bg); }
</style>
