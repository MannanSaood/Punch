<script lang="ts">
  import type { Session } from '../shared/types.ts'
  import { nav } from './nav.svelte.ts'
  import { say } from './text.ts'

  let { session }: { session: Session } = $props()
</script>

{#if session.connection === 'direct'}
  <p class="row" role="status"><span class="dot on"></span><span><b>{say.connection.direct}</b><span class="t2">{say.connection.encrypted}</span></span></p>
{:else if session.connection === 'relay'}
  <div class="note" role="status">
    <p class="b" style="color:var(--text)">{say.connection.relay}</p>
    <p>{say.connection.relayNote}</p>
  </div>
  <button class="btn s" onclick={() => nav.go({ at: 'network' })}>{say.connection.check}</button>
{/if}
