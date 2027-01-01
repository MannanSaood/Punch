<script lang="ts">
  // The same field as under "Receive", where nobody looked for it who wanted a
  // port or a chat.
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import { say } from './text.ts'

  let { what }: { what: 'chat' | 'ports' } = $props()
</script>

<Row icon="scan" title={say.receive.have} note={say.receive.haveNote} onclick={() => nav.go({ at: 'receive', for: what })} />
