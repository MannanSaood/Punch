<script lang="ts">
  // Something that takes a moment and that nobody can measure.
  import type { Snippet } from 'svelte'

  let { title, text, children }: { title: string; text: string; children?: Snippet } = $props()
</script>

<div class="scroll">
  <div class="center stack">
    <div class="bar indet" role="progressbar" aria-label={title}><i></i></div>
    <p role="status">{text}</p>
    {@render children?.()}
  </div>
</div>
