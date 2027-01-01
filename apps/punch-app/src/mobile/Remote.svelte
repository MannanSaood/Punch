<script lang="ts">
  // The remote of a computer: music and video at once, and the way to its
  // pointer and keyboard.
  import { onDestroy } from 'svelte'
  import * as api from '../shared/api.ts'
  import { feel } from '../shared/alive/feel.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import Dial from '../shared/alive/Dial.svelte'
  import { Remote } from '../shared/remote.svelte.ts'
  import { deviceName, punch, run } from './app.svelte.ts'
  import type { MediaKey } from '../shared/types.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { id }: { id: string } = $props()
  const name = $derived(deviceName(id))
  const looks = new Looks()
  $effect(() => looks.watch(() => [id], true))
  const view = $derived(looks.of[id])
  // What is not known yet is not refused.
  const plays = $derived(!view || view.permissions.includes('media'))
  const controls = $derived(view?.permissions.includes('control') ?? false)
  // svelte-ignore state_referenced_locally
  const remote = new Remote(punch, id)
  $effect(() => remote.watch())
  onDestroy(() => remote.end())

  const around: [MediaKey, IconName][] = [['previous', 'previous'], ['next', 'next'], ['quieter', 'quieter'], ['mute', 'mute'], ['louder', 'louder']]
  let dial = $state<Dial>()
  function press(key: MediaKey) {
    feel('remote', 'press')
    remote.press(key)
    if (key === 'louder' || key === 'quieter') dial?.run(key === 'louder')
  }
</script>

<Step title={name}>
  <div class="scroll whole">
    <div class="dial" role="group" aria-label={say.media.title(name)}>
      <!-- The ring is a second way to the three buttons at its open end. -->
      <Dial bind:this={dial} off={!plays} turned={(louder) => { feel('remote', 'tick'); remote.press(louder ? 'louder' : 'quieter') }} />
      <button class="play" disabled={!plays} aria-label={say.media.play_pause} onclick={() => press('play_pause')}>
        <span><Shape is="flower" size={44} look={plays ? 'full' : 'soft'} alive={plays} /></span>
        <Icon name="playPause" size={58} weight={1.4} />
      </button>
      {#each around as [key, icon] (key)}
        <button class={['around', key]} disabled={!plays} aria-label={say.media[key]} onclick={() => press(key)}><Icon name={icon} size={28} /></button>
      {/each}
    </div>
    <p class="n t2 mid-text" role="status">{remote.error || (view && !(plays && controls) ? say.device.locked(name, !plays && say.media.use, !controls && say.device.point) : '')}</p>
  </div>
  {#snippet foot()}
    <button class="btn" disabled={!controls} onclick={() => run(() => api.openPointer(id))}><Icon name={controls ? 'pointer' : 'lock'} />{say.device.touchpad}</button>
  {/snippet}
</Step>

<style>
  .whole { display: flex; flex-direction: column; align-items: center; justify-content: safe center; gap: 20px; }
  /* Everything in it goes by its size. */
  .dial { --d: min(100vw - 24px, 100dvh - 150px, 420px); position: relative; flex: none; width: var(--d); height: var(--d); container-type: size; }
  .dial button { position: absolute; translate: -50% -50%; display: grid; place-items: center; border-radius: 50%; touch-action: manipulation; }
  .play { left: 50%; top: 50%; width: 44cqw; height: 44cqw; color: var(--bg); }
  .play span { --unit: 1cqw; position: absolute; inset: 0; display: grid; place-items: center; }
  .play > :global(svg) { position: relative; width: 17cqw; height: 17cqw; }
  .around { --x: 50%; --y: 50%; left: var(--x); top: var(--y); width: max(48px, 16cqw); height: max(48px, 16cqw); transition: background .15s, scale .5s var(--spring); }
  .around:active { background: var(--raised-2); scale: .9; }
  .previous { --x: 17%; }
  .next { --x: 83%; }
  .quieter { --x: 25%; --y: 89%; }
  .mute { --y: 89%; }
  .louder { --x: 75%; --y: 89%; }
  .dial button:disabled { color: var(--text-3); }
  p { max-width: 24rem; }
  p:empty { display: none; }
</style>
