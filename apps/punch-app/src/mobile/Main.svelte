<script lang="ts">
  // The Android app: one screen at a time. What it may never do itself is in
  // docs/apps/APP_CONTRACT.md: accepting anything is not among these screens.
  import './style.css'
  import { onMount } from 'svelte'
  import { feel, feelWith } from '../shared/alive/feel.ts'
  import * as api from '../shared/api.ts'
  import { isOver, size, visible } from '../shared/format.ts'
  import { find, loadHere, punch, run, together, ui } from './app.svelte.ts'
  import Chat from './Chat.svelte'
  import Device from './Device.svelte'
  import Devices from './Devices.svelte'
  import Tvs from './Tvs.svelte'
  import { watchEdges } from './edges.svelte.ts'
  import Edit from './Edit.svelte'
  import Group from './Group.svelte'
  import Guide from './Guide.svelte'
  import History from './History.svelte'
  import Home from './Home.svelte'
  import Icon, { type IconName } from './Icon.svelte'
  import { nav, type Tab } from './nav.svelte.ts'
  import Network from './Network.svelte'
  import Pair from './Pair.svelte'
  import Ports from './Ports.svelte'
  import Problem from './Problem.svelte'
  import Receive from './Receive.svelte'
  import Remote from './Remote.svelte'
  import Send from './Send.svelte'
  import SendText from './SendText.svelte'
  import Session from './Session.svelte'
  import Several from './Several.svelte'
  import Settings from './Settings.svelte'
  import { watchTextSize } from './size.ts'
  import Terminals from './Terminals.svelte'
  import Vibration from './Vibration.svelte'
  import { say } from './text.ts'

  feelWith(api.feel)
  onMount(() => {
    const stops = [nav.start(), watchTextSize(), watchEdges()]
    void run(() => punch.start())
    void loadHere()
    shareCopied()
    return () => stops.forEach((stop) => stop())
  })

  // What went wrong belongs to the screen where it happened.
  $effect(() => {
    void nav.step
    ui.problem = ''
    ui.data = null
  })

  // Files that another app shared, also if that opened this app.
  let shown = 0
  $effect(() => {
    const count = punch.picked.length
    if (count > shown && nav.now.at !== 'send') nav.go({ at: 'send' })
    shown = count
  })
  // And text or a link.
  let offered = ''
  $effect(() => {
    const id = punch.offered?.id ?? ''
    if (id && id !== offered && nav.now.at !== 'text') nav.go({ at: 'text' })
    offered = id
  })
  $effect(() => {
    const [first] = punch.problems
    if (!first) return
    ui.problem = visible(first.message)
    punch.problems = []
  })

  // Something that another device started, once the person here said yes. Only
  // from a start page, so that it never takes away what somebody is doing. What
  // is short may be done before this page hears of it.
  const asked = new Set<string>()
  $effect(() => {
    for (const it of punch.sessions) {
      // Those of a group are all on one screen.
      if (it.group) continue
      if (it.state.is === 'question') asked.add(it.id)
      else if (asked.delete(it.id) && (!isOver(it) || it.state.is === 'done') && nav.isTab) nav.go({ at: 'session', id: it.id })
    }
  })

  // Nobody asked for it, so nobody has to hear that it did not work.
  const shareCopied = () => void api.shareCopied().catch(() => {})

  function escape(event: KeyboardEvent) {
    if (event.key !== 'Escape') return
    if (ui.data) ui.data = null
    else if (nav.now.at !== 'home') nav.back()
  }

  /** Every button gives way a little. The remote and the switches say themselves
   * what a touch of them feels like. */
  function tapped(event: MouseEvent) {
    const on = event.target instanceof Element && event.target.closest('button, label')
    if (on && !on.matches('[role=switch], .dial *')) feel('animations', 'soft')
  }

  const it = $derived(nav.now)
  const tabs: [Tab, IconName][] = [['home', 'home'], ['devices', 'devices'], ['history', 'history'], ['settings', 'settings']]
  const known = (id: string) => punch.devices.some((it) => it.id === id)
</script>

<svelte:window onclickcapture={tapped} onkeydown={escape} onfocus={shareCopied} />

<main class={nav.way}>
  {#if nav.isTab}<div class="fx"></div>{/if}
  {#if punch.started}
    {#key nav.step}
      {#if it.at === 'send'}<Send to={it.to} />
      {:else if it.at === 'text'}<SendText />
      {:else if it.at === 'receive'}<Receive what={it.for} />
      {:else if it.at === 'chat'}<Chat />
      {:else if it.at === 'terminal'}<Terminals />
      {:else if it.at === 'ports'}<Ports />
      {:else if it.at === 'remote'}<Remote id={it.id} />
      {:else if it.at === 'pair'}<Pair />
      {:else if it.at === 'tv'}<Tvs />
      {:else if it.at === 'guide'}<Guide />
      {:else if it.at === 'network'}<Network />
      {:else if it.at === 'vibration'}<Vibration />
      {:else if it.at === 'edit'}<Edit what={it.what} id={it.what === 'device' ? it.id : ''} />
      {:else if it.at === 'devices'}<Devices />
      {:else if it.at === 'history'}<History />
      {:else if it.at === 'settings'}<Settings />
      {:else if it.at === 'device' && known(it.id)}<Device id={it.id} />
      {:else if it.at === 'several' && find(it.group)}<Group host={find(it.group)!} />
      {:else if it.at === 'several' && together(it.group).length}<Several group={it.group} />
      {:else if it.at === 'session' && find(it.id)}<Session session={find(it.id)!} />
      {:else}<Home />{/if}
    {/key}
    {#if nav.isTab}
      <!-- It stays while the screens change, so that its mark can move. -->
      <nav class="tabs" aria-label={say.tabsLabel} style:--at={tabs.findIndex(([at]) => at === it.at)}>
        <span class="here"></span>
        {#each tabs as [at, icon] (at)}
          <button aria-current={it.at === at ? 'page' : undefined} onclick={() => nav.tab(at)}>
            <Icon name={icon} size={22} /><span>{say.tabs[at]}</span>
          </button>
        {/each}
      </nav>
    {/if}
  {/if}
  {#if ui.problem}
    <div class="trouble">
      <Problem title={ui.problem} />
      <button class="btn s" onclick={() => (ui.problem = '')}>{say.close}</button>
    </div>
  {/if}
  {#if ui.data}
    <div class="sheet" role="dialog" aria-modal="true" aria-labelledby="data">
      <div class="in">
        <div class="scroll stack">
          <!-- svelte-ignore a11y_autofocus -->
          <h2 class="h" id="data" tabindex="-1" autofocus>{say.data.title}</h2>
          <p>{say.data.text(size(ui.data.size))}</p>
          <p class="t2">{say.data.note}</p>
        </div>
        <div class="foot two">
          <button class="btn" onclick={() => (ui.data = null)}>{say.data.wait}</button>
          <button class="btn p" onclick={() => { const go = ui.data?.go; ui.data = null; go?.() }}>{say.data.use(size(ui.data.size))}</button>
        </div>
      </div>
    </div>
  {/if}
</main>

<style>
  .trouble { position: absolute; inset: auto 0 0; z-index: 4; display: grid; gap: 10px; padding: 16px; background: var(--raised); border-radius: 28px 28px 0 0; animation: up .5s var(--glide); }
</style>
