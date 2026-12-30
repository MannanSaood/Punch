<script lang="ts">
  import type { Snippet } from 'svelte'
  let { title = 'Details', children }: { title?: string; children: Snippet } = $props()
</script>

<details><summary>{title}</summary><div class="stack tight">{@render children()}</div></details>
