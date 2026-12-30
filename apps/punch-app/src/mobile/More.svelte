<script lang="ts">
  // What only some people need, one tap away.
  import type { Snippet } from 'svelte'
  let { title, children }: { title: string; children: Snippet } = $props()
</script>

<details><summary>{title}</summary><div class="stack near n t2">{@render children()}</div></details>
