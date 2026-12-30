<script lang="ts">
  import { useDesk, type Page } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  let { to, children }: { to: Page; children: import('svelte').Snippet } = $props()
  const desk = useDesk()
</script>

<div><button class="back" onclick={() => desk.go(to)}><Icon name="back" />{@render children()}</button></div>
