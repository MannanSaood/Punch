<script lang="ts">
  // The way back, and next to it what this page is.
  import { useDesk, type Page } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  /** `label` is where it leads. */
  let { to, id, label, title }: { to: Page; id?: string; label: string; title?: string } = $props()
  const desk = useDesk()
</script>

<div class="way">
  <button class="square" aria-label="Back to {label}" title="{label} (Esc)" onclick={() => desk.go(to, id)}><Icon name="back" /></button>
  {#if title}<h1 id="title" tabindex="-1">{title}</h1>{/if}
</div>

<style>
  .way { display: flex; align-items: center; gap: 0.5rem; margin-left: -0.625rem; }
  button { flex: none; color: var(--text-2); }
</style>
