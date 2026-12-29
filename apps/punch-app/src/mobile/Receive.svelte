<script lang="ts">
  import CodeEntry from './CodeEntry.svelte'
  import { say } from './text.ts'
</script>

<CodeEntry title={say.receive.title} text={say.receive.text} note={say.receive.note} />
