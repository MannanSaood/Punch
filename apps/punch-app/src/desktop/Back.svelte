<script lang="ts">
  import { useDesk, type Page } from './desk.svelte.ts'
  let { to, children }: { to: Page; children: import('svelte').Snippet } = $props()
  const desk = useDesk()
</script>

<div><button class="link" onclick={() => desk.go(to)}>{@render children()}</button></div>
