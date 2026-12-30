<script lang="ts">
  import * as api from '../shared/api.ts'
  import type { NetworkCheck } from '../shared/types.ts'
  import Wall from '../shared/alive/Wall.svelte'
  import { here, run } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'
  import Wait from './Wait.svelte'

  let result = $state<NetworkCheck>()
  let busy = $state(true)
  const check = () =>
    run(async () => {
      busy = true
      try {
        result = await api.checkNetwork()
      } finally {
        busy = false
      }
    })
  $effect(() => void check())

  const rows = $derived.by((): [string, string, boolean][] => {
    if (!result) return []
    const { online, ipv4, ipv6, nat, port_mapping, vpn } = result.found
    const works = (it: boolean) => (it ? say.network.works : say.network.missing)
    const all: [string, string, boolean][] = [
      [say.network.online, works(online), online],
      [say.network.ipv4, works(ipv4), ipv4],
      [say.network.ipv6, works(ipv6), ipv6],
      [say.network.nat, say.network.nats[nat] ?? say.network.nats.unknown!, nat === 'none' || nat === 'normal'],
      [say.network.mapping, say.network.mappings[port_mapping] ?? say.network.missing, port_mapping === 'works'],
    ]
    if (vpn) all.push([say.network.vpn, say.network.vpnOn, false])
    return all
  })
</script>

<Step title={say.network.title}>
  {#if busy}
    <Wait title={say.network.running} text={say.network.runningNote} />
  {:else}
    <div class="scroll">
      {#if result}
        <div class="stack">
          <div>
            <Wall how={result.outlook === 'good' ? 'direct' : result.outlook === 'unknown' ? 'alone' : 'relay'} mine={here.form} />
            <p class="b mid-text" style="margin-top:12px">{say.network[result.outlook]}</p>
          </div>
          <div>
            {#each rows as [name, text, good] (name)}
              <div class="item"><span class={['ic', { good }]}><Icon name={good ? 'ok' : 'x'} size={18} /></span><div class="g"><p class="b">{name}</p><p class="n t2">{text}</p></div></div>
            {/each}
          </div>
          {#if result.advice.length}
            <section><h2 class="lab">{say.network.can}</h2>{#each result.advice as it}<p class="item">{it}</p>{/each}</section>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  {#snippet foot()}<button class="btn" disabled={busy} onclick={check}>{say.network.again}</button>{/snippet}
</Step>

<style>
  .good { background: var(--text); color: var(--bg); }
</style>
