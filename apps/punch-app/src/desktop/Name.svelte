<script lang="ts">
  // A name that somebody else wrote. The ending stands out, because
  // `photo.jpg.exe` depends on it. Left to right, whatever the letters are.
  import { ending, visible } from '../shared/format.ts'
  let { text, file = false }: { text: string; file?: boolean } = $props()
</script>

{#if file}<span class="name" dir="ltr">{ending(text)[0]}<span class="ending">{ending(text)[1]}</span></span
  >{:else}<span class="name" dir="ltr">{visible(text)}</span>{/if}
