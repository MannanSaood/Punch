<script lang="ts">
  // Where a connection stands, as the wall between two devices.
  import Drops from '../shared/alive/Drops.svelte'
  import Tick from '../shared/alive/Tick.svelte'
  import Wall from '../shared/alive/Wall.svelte'
  import { connection } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { drawing } from './draw.ts'
  import { useDesk } from './desk.svelte.ts'
  import Name from './Name.svelte'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  const now = $derived(session.state.is)
  const how = $derived(now === 'trying' ? 'trying' : now === 'running' ? session.connection : null)
  const files = $derived((session.kind === 'send' || session.kind === 'receive') && (now === 'running' || now === 'done'))
  const percent = $derived(session.progress?.total ? Math.floor((session.progress.done / session.progress.total) * 100) : 0)
  /** A small file is there before anybody sees it leave. */
  const justNow = $derived(!!session.ended && Date.now() - Date.parse(session.ended) < 2500)
  const why = {
    direct: "Nothing in between. Each device sees the other's IP address.",
    trying: 'Nothing is sent yet. Punch gives this a few seconds first.',
    relay: 'There is no direct way yet. Punch keeps looking for one.',
  }
</script>

<div class="scene" role="group" aria-label="Connection">
  {#if files}<Drops value={now === 'done' ? 100 : percent} label="Progress" way={session.kind === 'send' ? 'out' : 'in'} over={now === 'done'} from={now === 'done' && justNow ? 0 : undefined} />
  {:else if now === 'done'}<Tick size={5.5} />
  {:else}
    <Wall {...drawing(session, desk.here)} />
    <div class="ends"><Name text={desk.here?.name ?? 'This computer'} />{#if session.peer}<Name text={session.peer.name} />{:else}<span>Other device</span>{/if}</div>
  {/if}
  {#if how}
    <span class="tag"><i class={{ on: how === 'direct' }}></i>{connection(session)}</span>
    <span class="note">{why[how]}
      {#if how === 'relay'}<button class="link note" onclick={() => desk.go('network')}>Check this network</button>{/if}
    </span>
  {/if}
</div>
