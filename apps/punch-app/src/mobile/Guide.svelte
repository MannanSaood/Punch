<script lang="ts">
  import { onDestroy } from 'svelte'
  import { Guide } from '../shared/alive/guide.svelte.ts'
  import Wall from '../shared/alive/Wall.svelte'
  import { nav } from './nav.svelte.ts'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const guide = new Guide()
  onDestroy(() => guide.stop())
  const next = () => (guide.last ? nav.back() : guide.go(guide.at + 1))
</script>

<Step title={say.guide.title} back={() => (guide.at ? guide.go(guide.at - 1) : nav.back())} two>
  {#snippet beside()}{#if !guide.last}<button class="btn quiet s" onclick={() => nav.back()}>{say.guide.skip}</button>{/if}{/snippet}
  <div class="scroll">
    <div class="center stack">
      <!-- The buttons below do the same. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="scene" onclick={() => guide.at === 0 && guide.act()}><Wall {...guide.scene} /></div>
      {#if guide.at === 1}<p class="machine b typed" aria-hidden="true">{guide.typed}</p>{/if}
      {#key guide.at}<h2 class="h">{guide.step.title}</h2>{/key}
      <p class="t2" aria-live="polite">{guide.done ? guide.step.after : guide.step.text}</p>
      <div class="steps" role="img" aria-label={say.guide.at(guide.at + 1, guide.count)}>
        {#each { length: guide.count } as _, index}<i class={{ on: index === guide.at }}></i>{/each}
      </div>
    </div>
  </div>
  {#snippet foot()}
    <button class={['btn', { p: !guide.done }]} disabled={guide.busy} onclick={() => guide.act()}>{guide.done ? guide.step.again : guide.step.act}</button>
    {#if guide.done}<button class="btn p" onclick={next}>{guide.last ? say.finished : say.next}</button>{/if}
  {/snippet}
</Step>

<style>
  .scene { width: 100%; padding: 12px 0; }
  .typed { font-size: calc(1.5rem * min(var(--s), 1.3) / var(--s)); letter-spacing: .04em; white-space: nowrap; }
  .steps { display: flex; gap: 8px; }
  .steps i { width: 8px; height: 8px; border-radius: 4px; background: var(--control); transition: width .5s var(--spring), background .2s; }
  .steps .on { width: 28px; background: var(--text); }
</style>
