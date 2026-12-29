<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Change, Settings } from '../shared/types.ts'
  import { run } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import Switch from './Switch.svelte'
  import { say } from './text.ts'

  let now = $state<Settings>()
  let name = $state('')
  let busy = $state(false)
  const load = async () => {
    now = await api.settings()
    name = (await api.thisDevice()).name
  }
  $effect(() => void run(load))

  /** Some changes open a question first. What is shown is what is true. */
  const change = (it: Change) =>
    run(async () => {
      busy = true
      try {
        await api.changeSettings(it)
      } finally {
        await load()
        busy = false
      }
    })
  const relay = (it: string) =>
    !it ? say.settings.relayPublic : it === 'disabled' ? say.settings.relayOff : visible(it)
</script>

<Step title={say.settings.title}>
  <div class="scroll">
    {#if now}
      <Row plain title={say.settings.name} note={visible(name)} onclick={() => nav.go({ at: 'edit', what: 'name' })} />
      <div class="item"><div class="g"><p>{say.settings.folder}</p><p class="n t2">{now.saved_in}</p></div></div>
      <Row plain title={say.settings.server} note={visible(now.server)} onclick={() => nav.go({ at: 'edit', what: 'server' })} />
      <Row plain title={say.settings.relay} note={relay(now.relay)} onclick={() => nav.go({ at: 'edit', what: 'relay' })} />
      <Switch {busy} title={say.settings.direct} note={say.settings.directNote} on={now.direct_only} change={(direct_only) => change({ direct_only })} />
      <Switch {busy} title={say.settings.data} note={say.settings.dataNote} on={now.warn_mobile_data} change={(warn_mobile_data) => change({ warn_mobile_data })} />
      <Switch {busy} title={say.settings.keep} note={say.settings.keepNote} on={now.keep_history} change={(keep_history) => change({ keep_history })} />
      {#if now.keep_history}
        <Switch {busy} title={say.settings.chats} note={say.settings.chatsNote} on={now.chat_log} change={(chat_log) => change({ chat_log })} />
      {/if}
      <Row icon="net" plain title={say.settings.network} note={say.settings.networkNote} onclick={() => nav.go({ at: 'network' })} />
    {/if}
  </div>
</Step>
