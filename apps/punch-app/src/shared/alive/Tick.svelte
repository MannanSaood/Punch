<script lang="ts">
  // It worked: a shape that opens up, and a tick that is written into it.
  import { onMount } from 'svelte'
  import { feel } from './feel.ts'
  import Shape from './Shape.svelte'
  let { size = 6 }: { size?: number } = $props()
  onMount(() => feel('animations', 'done'))
</script>

<span class="tick" style:--size={size}>
  <span class="ring"></span>
  <Shape is="sun" {size} alive>
    <svg viewBox="0 0 24 24"><path d="M5 12.5l4.6 4.6L19 7.5" pathLength="1" /></svg>
  </Shape>
</span>

<style>
  .tick { position: relative; display: inline-grid; place-items: center; }
  .ring { position: absolute; inset: 0; border: 2px solid var(--text); border-radius: 50%; opacity: 0; animation: ring .8s .16s ease-out; }
  svg { width: calc(var(--size) * var(--unit, 1rem) / 2); height: auto; }
  path { fill: none; stroke: currentColor; stroke-width: 2.6; stroke-linecap: round; stroke-linejoin: round; stroke-dasharray: 1; animation: write .34s .18s ease-out backwards; }
  @keyframes write { from { stroke-dashoffset: 1; } }
  @keyframes ring { from { opacity: .7; transform: scale(.7); } to { opacity: 0; transform: scale(1.7); } }
  @media (prefers-reduced-motion: reduce) { path, .ring { animation: none; } }
</style>
