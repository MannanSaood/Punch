<script lang="ts">
  // The logo as a live drawing: two devices, and the wall between them.
  import { connection } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import Name from './Name.svelte'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  const word = $derived(connection(session))
  const how = $derived(session.state.is === 'trying' ? 'trying' : session.connection)
  const why = {
    direct: "Nothing in between. Each device can see the other's IP address.",
    trying: 'Nothing is sent yet. Punch gives this a few seconds first.',
    relay: 'There is no direct way yet. Punch keeps looking for one.',
  }
</script>

{#if how}
  <div class="path" role="group" aria-label="Connection">
    <Name text={desk.here?.name ?? 'This computer'} />
    <svg viewBox="0 0 256 80" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true">
      <circle cx="9" cy="44" r="7" fill="currentColor" stroke="none" />
      <circle cx="247" cy="44" r="7" fill="currentColor" stroke="none" />
      {#if how === 'direct'}
        <path d="M122 4h12v24a18 18 0 0 0-12 0zM122 80h12V60a18 18 0 0 1-12 0z" fill="currentColor" stroke="none" />
        <path d="M9 44h238" stroke-width="4" />
      {:else if how === 'relay'}
        <path d="M122 26h12v54h-12z" fill="currentColor" stroke="none" />
        <path d="M9 44C50 44 70 12 118 12h20c48 0 68 32 109 32" />
      {:else}
        <path d="M122 4h12v76h-12z" fill="currentColor" stroke="none" />
        <path d="M9 44h104M247 44H143" stroke-dasharray="10 7" />
      {/if}
    </svg>
    {#if session.peer}<Name text={session.peer.name} />{:else}<span>Other device</span>{/if}
    <span class="caption">{word}</span>
    <span class="why note">{why[how]}
      {#if how === 'relay'}<button class="link note" onclick={() => desk.go('network')}>Check this network</button>{/if}
    </span>
  </div>
{/if}
