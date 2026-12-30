<script lang="ts">
  import { onDestroy } from 'svelte'
  import { Guide } from '../../shared/alive/guide.svelte.ts'
  import Wall from '../../shared/alive/Wall.svelte'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'

  const desk = useDesk()
  const guide = new Guide()
  onDestroy(() => guide.stop())
  const next = () => (guide.last ? desk.go('home') : guide.go(guide.at + 1))
</script>

<Back to="home" label="Home" />
<h1 class="sr" id="title" tabindex="-1">How it works</h1>
<div class="scene fill">
  <!-- The buttons below do the same. -->
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="wall" onclick={() => guide.at === 0 && guide.act()}><Wall {...guide.scene} /></div>
  {#if guide.at === 1}<p class="machine typed" aria-hidden="true">{guide.typed}</p>{/if}
  <h2 class="title">{guide.step.title}</h2>
  <p class="lead" aria-live="polite">{guide.done ? guide.step.after : guide.step.text}</p>
  <div class="steps" role="img" aria-label="Step {guide.at + 1} of {guide.count}">
    {#each { length: guide.count } as _, index}<i class={{ on: index === guide.at }}></i>{/each}
  </div>
<div class="buttons">
  {#if guide.at}<button class="large" onclick={() => guide.go(guide.at - 1)}>Back</button>{/if}
  <button class={['large', { main: !guide.done }]} aria-disabled={guide.busy} onclick={() => guide.act()}>{guide.done ? guide.step.again : guide.step.act}</button>
  {#if guide.done}<button class="main large" onclick={next}>{guide.last ? 'Finished' : 'Continue'}</button>{/if}
</div>
</div>

<style>
  .scene { align-content: center; gap: 0.875rem; }
  .wall { width: 100%; --wall: 52rem; margin-bottom: 1rem; }
  .title { font-size: min(2.25rem, 9.5cqi); }
  .buttons { justify-content: center; margin-top: 1.25rem; }
  .typed { font-size: 1.5rem; font-weight: 700; letter-spacing: 0.04em; }
  .steps { display: flex; gap: 0.5rem; margin-top: 0.5rem; }
  .steps i { width: 0.5rem; height: 0.5rem; border-radius: 0.25rem; background: var(--control); transition: width 0.5s var(--spring), background 0.2s; }
  .steps .on { width: 1.75rem; background: var(--text); }
</style>
