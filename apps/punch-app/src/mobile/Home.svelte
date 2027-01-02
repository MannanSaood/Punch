<script lang="ts">
  import { onMount } from 'svelte'
  import * as api from '../shared/api.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { seen } from '../shared/alive/guide.svelte.ts'
  import { connection, isOver, level } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { active, find, here, punch, run, stop, stopping, subject, together, who } from './app.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Start from './Start.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let online = $state(navigator.onLine)
  let used = $state(true)
  let hidden = $state(seen())
  onMount(() => run(async () => (used = (await api.history()).length > 0)))

  const first = $derived(!used && !hidden && !punch.devices.length && !punch.sessions.length)
  const icons: Partial<Record<Session['kind'], IconName>> = {
    send: 'up', receive: 'down', hand_out: 'up', collect: 'down', open: 'down', share_port: 'port', use_port: 'port', chat: 'chat', terminal: 'terminal', pointer: 'pointer', pair: 'devices', send_clipboard: 'clipboard', receive_clipboard: 'clipboard',
  }
  const percent = (it: Session) => (it.progress?.total ? Math.floor((it.progress.done / it.progress.total) * 100) : undefined)

  /** Those that were started together are one row. */
  const rows = $derived(active().filter((it, index, all) => !it.group || all.findIndex((one) => one.group === it.group) === index).map((it) => (it.group && find(it.group)) || it))
  const percentOf = (it: Session) => {
    if (!it.group) return percent(it)
    const all = together(it.group).filter((one) => !isOver(one) || one.state.is === 'done')
    return all.length ? Math.floor(all.reduce((sum, one) => sum + level(one), 0) / all.length) : undefined
  }
  const stopRow = (it: Session) => (it.group ? [...together(it.group), find(it.group)].filter((one) => one !== undefined).forEach((one) => isOver(one) || stop(one.id)) : stop(it.id))

  function status(it: Session) {
    if (stopping.has(it.id)) return say.stopping
    if (it.group) {
      const count = together(it.group).length
      if (!find(it.group)) return `${say.several.to(count)}, ${percentOf(it)}%`
      return count ? `${say.group.people(count)}, ${percentOf(it) ?? 0}%` : say.group.nobody
    }
    if (it.state.is === 'joining') return say.join.waiting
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
    <Start off={!online} busy={active().some((it) => it.state.is === 'running')} />
    {#each rows as it (it.group ?? it.id)}
      <section class="now" aria-label={say.home.running}>
        <span class="ic" style="background:var(--raised-2)"><Icon name={icons[it.kind] ?? 'file'} size={20} /></span>
        <button class="g" aria-label={say.home.open(`${subject(it)}, ${status(it)}`)} onclick={() => nav.go(it.group ? { at: 'several', group: it.group } : { at: 'session', id: it.id })}>
          <span class="name" style="display:block">{subject(it)}</span>
          <span class="n t2" style="display:block">{status(it)}</span>
        </button>
        <button class="btn s" style="background:var(--raised-2)" aria-label={say.home.stopThis(subject(it))} onclick={() => stopRow(it)}>{say.stop}</button>
        {#if percentOf(it) !== undefined}<i class="how-far" style:width="{percentOf(it)}%"></i>{/if}
      </section>
    {/each}
  </div>
</Step>

<style>
  .hello { flex: none; }
</style>
