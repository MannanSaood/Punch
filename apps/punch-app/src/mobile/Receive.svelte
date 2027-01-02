<script lang="ts">
  import * as api from '../shared/api.ts'
  import { run } from './app.svelte.ts'
  import CodeEntry from './CodeEntry.svelte'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import { say } from './text.ts'

  let { what }: { what?: 'chat' | 'ports' } = $props()
  const collect = () => run(async () => nav.replace({ at: 'several', group: await api.collect() }))
</script>

<CodeEntry title={what ? say.receive.code : say.receive.title} text={what ? say.receive.from[what] : say.receive.text}>
  {#if !what}<div><Row icon="down" title={say.group.collect} note={say.group.collectNote} onclick={collect} /></div>{/if}
</CodeEntry>
