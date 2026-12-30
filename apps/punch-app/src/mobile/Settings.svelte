<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Change, Reach, Settings } from '../shared/types.ts'
  import { run } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import Switch from './Switch.svelte'
  import { say } from './text.ts'

  let now = $state<Settings>()
  let reach = $state<Reach>()
  let name = $state('')
  let busy = $state(false)
  const load = async () => {
    now = await api.settings()
    name = (await api.thisDevice()).name
    reach = await api.reach()
  }
  $effect(() => void run(load))

  // The notification and the tile change it too, and so do the settings of Android.
  const again = async () => {
    if (!document.hidden) reach = await api.reach()
  }

  /** Some changes open a question first. What is shown is what is true. */
  const ask = (it: () => Promise<unknown>) =>
    run(async () => {
      busy = true
      try {
        await it()
      } finally {
        await load()
        busy = false
      }
    })
  const change = (it: Change) => ask(() => api.changeSettings(it))
  const relay = (it: string) =>
    !it ? say.settings.relayPublic : it === 'disabled' ? say.settings.relayOff : visible(it)
</script>

<svelte:document onvisibilitychange={() => void run(again)} />

<Step title={say.settings.title}>
  <div class="scroll">
    {#if now}
      <div class="stack">
        <section>
          <h2 class="lab">{say.settings.phone}</h2>
          <Row icon="phone" title={say.settings.name} note={visible(name)} onclick={() => nav.go({ at: 'edit', what: 'name' })} />
          <Row icon="file" title={say.settings.folder} note={now.saved_in} />
          <Row icon="play" title={say.guide.open} onclick={() => nav.go({ at: 'guide' })} />
        </section>
        <section>
          <h2 class="lab">{say.settings.connection}</h2>
          {#if reach}
            <Switch {busy} title={say.settings.reach} note={say.settings.reachNote} on={reach.on} change={(on) => ask(() => api.setReach(on))} />
            {#if reach.on && reach.limited}
              <Row icon="warn" title={say.settings.battery} note={say.settings.batteryNote} onclick={() => run(api.openBattery)} />
            {/if}
          {/if}
          <Switch {busy} title={say.settings.direct} note={say.settings.directNote} on={now.direct_only} change={(direct_only) => change({ direct_only })} />
          <Switch {busy} title={say.settings.data} note={say.settings.dataNote} on={now.warn_mobile_data} change={(warn_mobile_data) => change({ warn_mobile_data })} />
          <Row icon="net" title={say.settings.network} onclick={() => nav.go({ at: 'network' })} />
          <Row title={say.settings.server} note={visible(now.server)} onclick={() => nav.go({ at: 'edit', what: 'server' })} />
          <Row title={say.settings.relay} note={relay(now.relay)} onclick={() => nav.go({ at: 'edit', what: 'relay' })} />
        </section>
        <section>
          <h2 class="lab">{say.settings.privacy}</h2>
          <Switch {busy} title={say.settings.keep} note={say.settings.keepNote} on={now.keep_history} change={(keep_history) => change({ keep_history })} />
          {#if now.keep_history}
            <Switch {busy} title={say.settings.chats} note={say.settings.chatsNote} on={now.chat_log} change={(chat_log) => change({ chat_log })} />
          {/if}
        </section>
      </div>
    {/if}
  </div>
</Step>
