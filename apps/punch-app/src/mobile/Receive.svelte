<script lang="ts">
  import * as api from '../shared/api.ts'
  import { run } from './app.svelte.ts'
  import CodeEntry from './CodeEntry.svelte'
  import { nav } from './nav.svelte.ts'
  import { say } from './text.ts'

  let { what }: { what?: 'chat' | 'ports' } = $props()
  const collect = () => run(async () => nav.replace({ at: 'several', group: await api.collect() }))
</script>

<CodeEntry title={what ? say.receive.code : say.receive.title} text={what ? say.receive.from[what] : say.receive.text}>
  {#if !what}<button type="button" class="btn quiet" onclick={collect}>{say.group.from}</button>{/if}
</CodeEntry>
