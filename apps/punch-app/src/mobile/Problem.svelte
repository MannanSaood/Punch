<script lang="ts">
  import { onMount } from 'svelte'
  import { feel } from '../shared/alive/feel.ts'

  let { title, text = '' }: { title: string; text?: string } = $props()
  onMount(() => feel('animations', 'wrong'))
</script>

<div class="err" role="alert">
  <p class="b chosen">{title}</p>
  {#if text}<p class="n t2 chosen">{text}</p>{/if}
</div>
