<script lang="ts">
  // Whether paired devices reach this phone while Punch is closed.
  import * as api from '../shared/api.ts'
  import type { Reach } from '../shared/types.ts'
  import { run } from './app.svelte.ts'
  import Row from './Row.svelte'
  import Switch from './Switch.svelte'
  import { say } from './text.ts'

  /** Right after pairing: only for whoever has not turned it on before. */
  let { offer = false }: { offer?: boolean } = $props()
  let reach = $state<Reach>()
  let before = $state(true)
  let busy = $state(false)
  const load = async () => (reach = await api.reach())
  $effect(() => void run(async () => (before = (await load()).on)))

  // The notification and the tile change it too, and so do the settings of Android.
  const again = async () => {
    if (!document.hidden) await load()
  }

  /** A question opens first. What is shown is what is true. */
  const change = (on: boolean) =>
    run(async () => {
      busy = true
      try {
        await api.setReach(on)
      } finally {
        await load()
        busy = false
      }
    })
</script>

<svelte:document onvisibilitychange={() => void run(again)} />

{#if reach && !(offer && before)}
  {#if offer}<div>{@render rows(reach)}</div>{:else}{@render rows(reach)}{/if}
{/if}

{#snippet rows(now: Reach)}
  <Switch {busy} title={say.settings.reach} note={say.settings.reachNote} on={now.on} {change} />
  {#if now.on && now.limited}
    <Row icon="warn" title={say.settings.battery} note={say.settings.batteryNote} onclick={() => run(api.openBattery)} />
  {/if}
{/snippet}

<style>
  div { width: 100%; text-align: left; }
</style>
