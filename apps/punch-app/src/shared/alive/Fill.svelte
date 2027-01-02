<script lang="ts">
  // A device that fills up with what it gets. How far it is stands in words
  // next to it.
  import type { Snippet } from 'svelte'
  import type { Form } from './body.ts'
  import Shape from './Shape.svelte'

  type Props = {
    is: Form
    /** From 0 to 100. */
    value: number
    size?: number
    /** Nothing more gets there. */
    off?: boolean
    children: Snippet
  }
  let { is, value, size = 6, off = false, children }: Props = $props()
</script>

<span class="fill" aria-hidden="true" style:--empty="{100 - value}%">
  <Shape {is} {size} look={off ? 'line' : 'soft'}>{@render children()}</Shape>
  {#if !off}<span class="level"><Shape {is} {size}>{@render children()}</Shape></span>{/if}
</span>

<style>
  .fill { position: relative; display: inline-grid; }
  .fill > :global(*) { grid-area: 1 / 1; }
  /* A little more on all sides, because a shape can bulge. */
  .level { display: inline-grid; clip-path: inset(var(--empty) -10% -10%); transition: clip-path 0.6s var(--glide, ease-out); }
  @media (prefers-reduced-motion: reduce) { .level { transition: none; } }
</style>
