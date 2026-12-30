<script lang="ts">
  import { askClearHistory } from '../../shared/api.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import { matches, moment, outcome, pastTitle, pastWho, type Filter } from '../past.ts'

  const desk = useDesk()
  let filter = $state<Filter>('all')
  let shown = $state(100)
  $effect(() => {
    void desk.over
    void desk.loadPast()
  })
  const filters: [Filter, string][] = [
    ['all', 'All'], ['files', 'Files'], ['ports', 'Ports'], ['chats', 'Chats'], ['terminals', 'Terminal'],
  ]
  const found = $derived(desk.past?.filter((it) => matches(it, filter)) ?? [])

  async function clear() {
    if (!(await desk.run(askClearHistory))) return
    await desk.loadPast()
    await desk.settle()
    desk.tell('The history was cleared.')
  }
</script>

<h1 id="title" tabindex="-1">History</h1>
{#if !desk.past}
  <p>Reading the history</p>
{:else if !desk.past.length}
  <div class="scene"><Shape is="flower" look="soft" size={6} alive><Icon name="history" /></Shape><p class="lead">Nothing here yet. Transfers, ports, chats and terminals appear here, without their contents.</p></div>
  <div><button class="main" onclick={() => desk.pick('')}>Send a file</button></div>
{:else}
  <div class="tabs" role="group" aria-label="Show">
    {#each filters as [value, text] (value)}
      <button aria-pressed={filter === value} onclick={() => { filter = value; shown = 100 }}>{text}</button>
    {/each}
  </div>
  {#if found.length}
    <table>
      <thead><tr><th scope="col">When</th><th scope="col">What</th><th scope="col">Who</th><th scope="col">Connection</th><th scope="col">Result</th></tr></thead>
      <tbody>
        {#each found.slice(0, shown) as it, index (index)}
          <tr>
            <td class="note">{moment(it.ended)}</td>
            <td><b class="name" dir="ltr">{pastTitle(it)}</b></td>
            <td class="name">{pastWho(it)}</td>
            <td>{it.connection === 'direct' ? 'Direct' : it.connection === 'relay' ? 'Through a relay' : ''}</td>
            <td>{outcome(it)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if found.length > shown}<div><button onclick={() => (shown += 100)}>Show more</button></div>{/if}
  {:else}
    <p class="lead">Nothing of this kind yet.</p>
  {/if}
  <p class="note">Shared with the punch command. Kept only on this computer.</p>
  <div><button class="warn" onclick={clear}>Clear history</button></div>
{/if}

<style>
  table { width: 100%; border-collapse: collapse; text-align: left; background: var(--card); border-radius: 1.25rem; }
  tr:last-child > td { border: 0; }
  th { font-weight: 400; color: var(--text-2); font-size: 0.8125rem; }
  th, td { padding: 0.625rem 1rem; border-bottom: 1px solid var(--line); vertical-align: top; }
  @container app (max-width: 44rem) {
    thead { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
    tr { display: grid; padding: 0.625rem 1rem; border-bottom: 1px solid var(--line); }
    td { border: 0; padding: 0; }
  }
</style>
