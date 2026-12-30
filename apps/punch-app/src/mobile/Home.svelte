<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from '../shared/api.ts'
  import { connection } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { active, punch, run, subject, who } from './app.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let online = $state(navigator.onLine)
  let used = $state(true)
  onMount(() => run(async () => (used = (await api.history()).length > 0)))

  const first = $derived(!used && !punch.devices.length && !punch.sessions.length)
  const icons: Partial<Record<Session['kind'], IconName>> = {
    send: 'up', receive: 'down', open: 'down', share_port: 'port', use_port: 'port', chat: 'chat', terminal: 'terminal', pair: 'devices',
  }

  function status(it: Session) {
    if (it.state.is === 'code') return say.code.waiting
    if (it.state.is === 'lost') return say.lost.title
    if (it.state.is === 'question') return say.wait.question
    if (it.state.is === 'asking') return say.wait.asking
    const parts = [who(it), connection(it)]
    if (it.progress?.total) parts.push(`${Math.floor((it.progress.done / it.progress.total) * 100)}%`)
    return parts.filter(Boolean).join(', ')
  }
</script>

<svelte:window ononline={() => (online = true)} onoffline={() => (online = false)} />

<Step title={say.app}>
  <div class="mid">
    {#if !online}
      <div class="pad"><Problem title={say.home.offline} text={say.home.offlineNote} /></div>
    {:else if first}
      <p class="t2 pad">{say.home.first}</p>
    {/if}
    <div class="duo">
      <button class="half" disabled={!online} onclick={() => nav.go({ at: 'send' })}>
        <Icon name="up" size={56} weight={1} /><span class="big1">{say.home.send}</span><span class="t2">{say.home.sendNote}</span>
      </button>
      <button class="half" disabled={!online} onclick={() => nav.go({ at: 'receive' })}>
        <Icon name="down" size={56} weight={1} /><span class="big1">{say.home.receive}</span><span class="t2">{say.home.receiveNote}</span>
      </button>
    </div>
    <section class="more" aria-label={say.home.more}>
      <button disabled={!online} onclick={() => nav.go({ at: 'terminals' })}>{say.home.terminal}</button>
      <button disabled={!online} onclick={() => nav.go({ at: 'ports' })}>{say.home.ports}</button>
      <button disabled={!online} onclick={() => nav.go({ at: 'chats' })}>{say.home.chat}</button>
    </section>
    {#each active() as it (it.id)}
      <section class="now" aria-label={say.home.running}>
        <Icon name={icons[it.kind] ?? 'file'} />
        <button class="g" aria-label={say.home.open(`${subject(it)}, ${status(it)}`)} onclick={() => nav.go({ at: 'session', id: it.id })}>
          <span class="name" style="display:block">{subject(it)}</span>
          <span class="n t2" style="display:block">{status(it)}</span>
        </button>
        <button class="btn s" aria-label={say.home.stopThis(subject(it))} onclick={() => run(() => api.stop(it.id))}>{say.stop}</button>
      </section>
    {/each}
  </div>
</Step>

<style>
  .pad { padding: 0 20px 16px; }
</style>
