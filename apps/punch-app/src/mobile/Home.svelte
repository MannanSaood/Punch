<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from '../shared/api.ts'
  import type { Form } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { seen } from '../shared/alive/guide.svelte.ts'
  import { connection } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { active, here, punch, run, subject, who } from './app.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let online = $state(navigator.onLine)
  let used = $state(true)
  let hidden = $state(seen())
  onMount(() => run(async () => (used = (await api.history()).length > 0)))

  const first = $derived(!used && !hidden && !punch.devices.length && !punch.sessions.length)
  const icons: Partial<Record<Session['kind'], IconName>> = {
    send: 'up', receive: 'down', open: 'down', share_port: 'port', use_port: 'port', chat: 'chat', terminal: 'terminal', pair: 'devices',
  }
  const more: ['chat' | 'terminal' | 'ports', IconName, Form][] = [['chat', 'chat', 'pill'], ['terminal', 'terminal', 'square'], ['ports', 'port', 'flower']]
  const percent = (it: Session) => (it.progress?.total ? Math.floor((it.progress.done / it.progress.total) * 100) : undefined)

  function status(it: Session) {
    if (it.state.is === 'code') return say.code.waiting
    if (it.state.is === 'lost') return say.lost.title
    if (it.state.is === 'question') return say.wait.question
    if (it.state.is === 'asking') return say.wait.asking
    const done = percent(it)
    return [who(it), connection(it), done === undefined ? '' : `${done}%`].filter(Boolean).join(', ')
  }
</script>

<svelte:window ononline={() => (online = true)} onoffline={() => (online = false)} />

<Step title={say.app}>
  {#snippet beside()}<Shape is={here.form} size={2.5} alive />{/snippet}
  <div class="mid">
    {#if !online}
      <Problem title={say.home.offline} text={say.home.offlineNote} />
    {:else if first}
      <button class="item hello" onclick={() => nav.go({ at: 'guide' })}>
        <Shape turns={['triangle', 'cookie', 'pill', 'clover']} each={1.6} size={2.75}><Icon name="play" size={18} /></Shape>
        <span class="g"><span class="b" style="display:block">{say.guide.open}</span><span class="n t2">{say.guide.openNote}</span></span>
        <Icon name="go" size={18} />
      </button>
    {/if}
    <div class="board">
      <button class="half send" disabled={!online} onclick={() => nav.go({ at: 'send' })}>
        <span class="spot"><Shape is="cookie" size={5} alive><Icon name="up" size={34} weight={2} /></Shape></span>
        <span class="big1">{say.home.send}</span><span class="t2">{say.home.sendNote}</span>
      </button>
      <button class="half get" disabled={!online} onclick={() => nav.go({ at: 'receive' })}>
        <span class="spot"><Shape is="clover" look="soft" size={3.75} alive><Icon name="down" size={26} weight={2} /></Shape></span>
        <span class="big1">{say.home.receive}</span><span class="t2">{say.home.receiveNote}</span>
      </button>
      <div class="trio">
        {#each more as [at, icon, shape] (at)}
          <button class="half {at}" disabled={!online} onclick={() => nav.go({ at })}>
            <span class="spot"><Shape is={shape} look="soft" size={2.5} alive><Icon name={icon} size={20} /></Shape></span>
            <span class="big1">{say.home[at]}</span>
          </button>
        {/each}
      </div>
    </div>
    {#each active() as it (it.id)}
      <section class="now" aria-label={say.home.running}>
        <span class="ic" style="background:var(--raised-2)"><Icon name={icons[it.kind] ?? 'file'} size={20} /></span>
        <button class="g" aria-label={say.home.open(`${subject(it)}, ${status(it)}`)} onclick={() => nav.go({ at: 'session', id: it.id })}>
          <span class="name" style="display:block">{subject(it)}</span>
          <span class="n t2" style="display:block">{status(it)}</span>
        </button>
        <button class="btn s" style="background:var(--raised-2)" aria-label={say.home.stopThis(subject(it))} onclick={() => run(() => api.stop(it.id))}>{say.stop}</button>
        {#if percent(it) !== undefined}<i class="how-far" style:width="{percent(it)}%"></i>{/if}
      </section>
    {/each}
  </div>
</Step>

<style>
  .hello { flex: none; }
</style>
