<script lang="ts">
  import { onMount } from 'svelte'
  import { checkNetwork, copy } from '../../shared/api.ts'
  import type { NetworkCheck } from '../../shared/types.ts'
  import { formOf } from '../../shared/alive/body.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import Wall from '../../shared/alive/Wall.svelte'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import More from '../More.svelte'

  const desk = useDesk()
  let result = $state<NetworkCheck>()
  let running = $state(false)

  async function check() {
    ;[running, result] = [true, undefined]
    result = await desk.run(checkNetwork)
    running = false
    if (result) desk.say(outlook[result.outlook])
    await desk.settle()
  }
  onMount(() => void check())

  const outlook = {
    good: 'Direct connections should work to most networks.',
    mixed: 'Direct connections work to many networks. It also depends on the other side.',
    poor: 'Direct connections work to some networks. To others, a relay may be needed.',
    blocked: 'This network blocks direct connections. They only work inside it.',
    unknown: 'Punch could not find out how this network behaves.',
  }
  const nat: Record<string, string> = {
    none: 'None, or it changes nothing', normal: 'Keeps its port, which suits direct connections',
    hard: 'Uses a new port for every destination, which makes direct connections harder', unknown: 'Not known',
  }
  const mapping: Record<string, string> = {
    works: 'Works', behind_another_router: 'There is another router behind it', refused: 'Refused by the router',
    unavailable: 'Not offered by the router',
  }
  const rows = $derived.by((): [string, string][] => {
    if (!result) return []
    const { found } = result
    return [
      ['Relay', found.online ? 'Reachable. Used only when nothing else works' : 'Not reachable'],
      ['UDP over IPv4', found.ipv4 ? 'Works' : 'Does not work'],
      ['UDP over IPv6', found.ipv6 ? 'Works' : 'Does not work'],
      ['Router', nat[found.nat] ?? 'Not known'],
      ['Opening a port', mapping[found.port_mapping] ?? 'Not known'],
      ...(found.vpn ? [['VPN', 'On. A connection through it also counts as direct'] as [string, string]] : []),
    ]
  })
  const text = $derived(
    result ? [outlook[result.outlook], ...rows.map(([name, value]) => `${name}: ${value}`), ...result.advice].join('\n') : '',
  )
</script>

<Back to="settings" label="Settings" />
<div class="spread fill">
  {#if result}
    <div class="scene"><Wall how={result.outlook === 'good' ? 'direct' : result.outlook === 'unknown' ? 'alone' : 'relay'} mine={desk.here ? formOf(desk.here.name) : 'circle'} /></div>
  {:else}
    <div class="scene"><Shape turns={['cookie', 'pill', 'clover', 'gem', 'sun', 'triangle']} size={16} /></div>
  {/if}
  <div class="stack">
    <h1 id="title" tabindex="-1">Network check</h1>
    {#if running}
      <p class="lead" role="status">Testing UDP, IPv6 and your router. This takes a few seconds.</p>
    {:else}
      {#if result}
        <p class="says"><b>{outlook[result.outlook]}</b></p>
        {#if result.advice.length}
          <section class="stack tight">
            <h2>What helps</h2>
            <ul class="advice">{#each result.advice as line (line)}<li>{line}</li>{/each}</ul>
          </section>
        {/if}
        <More title="What was tested"><dl>{#each rows as [name, value] (name)}<dt>{name}</dt><dd>{value}</dd>{/each}</dl></More>
      {/if}
      <div class="buttons">
        <button class="main large" onclick={check}>Check again</button>
        {#if result}<button class="large" onclick={() => desk.run(async () => { await copy(text); desk.tell('Result copied.') })}>Copy result</button>{/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .says { font-size: 1.1875rem; line-height: 1.4; }
  .advice { display: grid; gap: 0.75rem; }
</style>
