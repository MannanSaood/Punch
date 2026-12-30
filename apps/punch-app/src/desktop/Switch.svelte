<script lang="ts">
  import type { Snippet } from 'svelte'

  // `change` may ask a question first. What is shown changes only afterwards.
  let { label, on, change, children, disabled = false }: {
    label: string
    on: boolean
    change: (on: boolean) => unknown
    children?: Snippet
    disabled?: boolean
  } = $props()
  const id = $props.id()
</script>

<div class="row">
  <div class="grow">
    <span id="{id}-label">{label}</span>
    {#if children}<span class="note" id="{id}-note">{@render children()}</span>{/if}
  </div>
  <button
    class="switch" role="switch" aria-checked={on} {disabled}
    aria-labelledby="{id}-label" aria-describedby={children ? `${id}-note` : undefined}
    onclick={() => change(!on)}><i></i><span>{on ? 'On' : 'Off'}</span></button>
</div>
