<script lang="ts">
  import CodeEntry from './CodeEntry.svelte'
  import { say } from './text.ts'

  let { what }: { what?: 'chat' | 'ports' } = $props()
</script>

<CodeEntry title={what ? say.receive.code : say.receive.title} text={what ? say.receive.from[what] : say.receive.text} />
