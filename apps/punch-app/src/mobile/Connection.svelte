<script lang="ts">
  import Wall from '../shared/alive/Wall.svelte'
  import type { Session } from '../shared/types.ts'
  import { drawing, here, who } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import { say } from './text.ts'

  let { session }: { session: Session } = $props()
</script>

<div>
  <Wall {...drawing(session)} />
  <p class="ends"><span>{here.name || say.thisPhone}</span><span>{who(session)}</span></p>
</div>
{#if session.connection}
  <div class="link">
    <p class="tag" role="status"><span class={['dot', { on: session.connection === 'direct' }]}></span>{session.connection === 'direct' ? say.connection.direct : say.connection.relay}</p>
    {#if session.connection === 'relay'}
      <p class="n t2">{say.connection.relayNote}</p>
      <button class="btn s" onclick={() => nav.go({ at: 'network' })}>{say.connection.check}</button>
    {/if}
  </div>
{/if}

<style>
  .link { display: grid; justify-items: center; gap: 10px; text-align: center; }
</style>
