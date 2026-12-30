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

<div class="head">
  <h1 id="title" tabindex="-1">History</h1>
  {#if desk.past?.length}
    <div class="tabs" role="group" aria-label="Show">
      {#each filters as [value, text] (value)}
        <button aria-pressed={filter === value} onclick={() => { filter = value; shown = 100 }}>{text}</button>
      {/each}
    </div>
  {/if}
</div>
{#if !desk.past}
  <p>Reading the history</p>
{:else if !desk.past.length}
  <div class="scene fill none">
    <Shape is="flower" look="soft" size={18} alive><Icon name="history" /></Shape>
    <p class="lead">Nothing here yet.</p>
    <button class="main large" onclick={() => desk.pick('')}>Send a file</button>
  </div>
{:else}
  {#if found.length}
    <table>
      <thead><tr><th scope="col">When</th><th scope="col">What</th><th scope="col">Who</th><th scope="col">Result</th></tr></thead>
      <tbody>
        {#each found.slice(0, shown) as it, index (index)}
          <tr>
            <td class="note">{moment(it.ended)}</td>
            <td><b class="name" dir="ltr">{pastTitle(it)}</b></td>
            <td class="name">{pastWho(it)}</td>
            <td>{outcome(it)}{it.connection === 'relay' ? ', through a relay' : ''}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if found.length > shown}<div><button onclick={() => (shown += 100)}>Show more</button></div>{/if}
  {:else}
    <p class="lead">Nothing of this kind yet.</p>
  {/if}
  <div class="head foot">
    <p class="note">Kept only on this computer.</p>
    <button class="warn" onclick={clear}>Clear history</button>
  </div>
{/if}

<style>
  .head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.75rem 1.5rem; }
  .none { align-content: center; gap: 1.25rem; }
  table { width: 100%; border-collapse: collapse; text-align: left; }
  tr:last-child > td { border: 0; }
  th { font-weight: 400; color: var(--text-2); font-size: 0.8125rem; }
  th, td { padding: 0.875rem 1.5rem 0.875rem 0; border-bottom: 1px solid var(--line); vertical-align: top; }
  @container app (max-width: 44rem) {
    thead { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
    tr { display: grid; padding: 0.75rem 0; border-bottom: 1px solid var(--line); }
    td { border: 0; padding: 0; }
  }
</style>
