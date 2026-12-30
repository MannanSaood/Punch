<script lang="ts">
  import { onMount } from 'svelte'
  import {
    askHosting, changeSettings, chooseFolder, setAutostart, setName, setTerminalLimits, settings, stopHosting,
  } from '../../shared/api.ts'
  import { visible } from '../../shared/format.ts'
  import type { Change, Settings } from '../../shared/types.ts'
  import { version } from '../../../package.json'
  import { keys, KILL, useDesk } from '../desk.svelte.ts'
  import { setTextSize, sizes, textSize } from '../scale.ts'
  import More from '../More.svelte'
  import Switch from '../Switch.svelte'

  const desk = useDesk()
  let now = $state<Settings>()
  let name = $state('')
  let server = $state('')
  let relay = $state('')
  let idle = $state(0)
  let max = $state(0)
  let text = $state(textSize())
  const here = $derived(desk.here)

  async function load() {
    const [all] = await Promise.all([desk.run(settings), desk.loadHere(), desk.loadDesktop()])
    if (all) [now, server, relay] = [all, all.server, all.relay]
    if (desk.here) [name, idle, max] = [desk.here.name, desk.here.idle_minutes, desk.here.max_minutes]
  }
  onMount(load)

  /** Whatever the answer is, this page shows what is true afterwards. */
  async function save(work: () => Promise<unknown>, done = '') {
    const result = await desk.run(work)
    const failure = desk.failure
    await load()
    desk.failure ||= failure
    await desk.settle()
    if (done && !failure && result !== false) desk.tell(done)
  }
  const change = (it: Change, done = '') => save(() => changeSettings(it), done)
  const submit = (work: () => unknown) => (event: SubmitEvent) => {
    event.preventDefault()
    void work()
  }

  const lengths = [5, 10, 15, 30, 60, 120, 240, 480]
  const choices = (value: number) => (lengths.includes(value) ? lengths : [...lengths, value].sort((a, b) => a - b))
  const minutes = (value: number) => (value < 60 ? `${value} minutes` : value === 60 ? '1 hour' : `${value / 60} hours`)

  let looking = $state(false)
  // Not `disabled`: that would take the focus away.
  async function look() {
    if (looking) return
    looking = true
    await desk.update()
    looking = false
  }

  const shortcuts: [string, string][] = [
    [keys('O'), 'Send files'],
    [keys('E'), 'Receive with a code'],
    [`${keys('1')} to ${keys('7')}`, 'Open a page'],
    [keys(','), 'Settings'],
    [`${keys('+')}, ${keys('-')}`, 'Larger or smaller text'],
    ['F6', 'Next part of the window'],
    ['Esc', 'Back. On a question: the safe answer'],
    [KILL, 'Stop every terminal session on this computer, from any program'],
  ]
</script>

<h1 id="title" tabindex="-1">Settings</h1>
{#if now && here}
<div class="spread">
<div class="stack">
  <section class="settings">
    <h2>This computer</h2>
    <form class="field" onsubmit={submit(() => save(() => setName(name), 'Name saved.'))}>
      <label for="own-name">Name other devices see</label>
      <div class="line">
        <input class="input" id="own-name" bind:value={name} autocomplete="off" />
        {#if name !== here.name}<button>Save</button>{/if}
      </div>
    </form>
    <div class="field">
      <p class="label">Save files in</p>
      <div class="buttons"><span class="name">{visible(now.saved_in)}</span><button onclick={() => save(chooseFolder)}>Change</button></div>
    </div>
    <div class="rows">
      {#if desk.desktop}
        <Switch label="Start Punch when I log in" on={desk.desktop.autostart} change={(on) => save(() => setAutostart(on))}>
          Off until you turn it on. It starts without a window{desk.desktop.tray ? '' : ', minimized'}.
        </Switch>
      {/if}
      <Switch label="Keep running when the window closes" on={now.keep_running} change={(on) => change({ keep_running: on })}>
        {desk.desktop?.tray === false
          ? 'This desktop may not show a tray icon, so Punch stays in the window list instead.'
          : 'Only the tray icon stays. Running sessions continue.'}
      </Switch>
    </div>
    <div class="buttons">
      <label for="text-size">Text size</label>
      <select id="text-size" bind:value={text} onchange={() => setTextSize(text)}>
        {#each sizes as it (it)}<option value={it}>{it} %</option>{/each}
      </select>
    </div>
  </section>

  <section class="settings">
    <h2>Connections</h2>
    <div class="rows">
      <Switch label="Direct only" on={now.direct_only} change={(on) => change({ direct_only: on })}>
        Never through a relay, so some networks will not work. Either way, a direct connection shows each device the other's IP address.
      </Switch>
    </div>
    <div><button onclick={() => desk.go('network')}>Check this network</button></div>
    <More title="Own servers">
    <form class="field" onsubmit={submit(() => change({ server }, 'Server changed.'))}>
      <label for="server">Punch server</label>
      <div class="line">
        <input class="input" id="server" bind:value={server} autocomplete="off" spellcheck="false" aria-describedby="server-note" />
        {#if server !== now.server}<button>Save</button>{/if}
      </div>
      <p class="note" id="server-note">Introduces devices to each other. It never sees the secret part of a code.</p>
    </form>
    <form class="field" onsubmit={submit(() => change({ relay }, 'Relay saved. Punch uses it from the next start.'))}>
      <label for="relay">Own relay</label>
      <div class="line">
        <input class="input" id="relay" bind:value={relay} autocomplete="off" spellcheck="false" aria-describedby="relay-note" />
        {#if relay !== now.relay}<button>Save</button>{/if}
      </div>
      <p class="note" id="relay-note">Used only when nothing direct works. Leave it empty to use the public relays. Counts from the next start.</p>
    </form>
    </More>
  </section>

</div>
<div class="stack">
  <section class="settings">
    <h2>Terminal</h2>
    <div class="rows">
      <Switch
        label="Paired devices may ask for a terminal here" on={here.hosting} disabled={!here.can_host && !here.hosting}
        change={(on) => save(async () => (on ? await askHosting() : await stopHosting()))}>
        {#if here.can_host || here.hosting}
          <b class="warn">Full control.</b> Each device also needs its own permission, and you approve every session.
        {:else}
          Not possible while Punch runs as Administrator or root. Start it as a normal user.
        {/if}
      </Switch>
    </div>
    <More title="Time limits">
    <form class="stack tight" onsubmit={submit(() => save(() => setTerminalLimits(idle, max), 'Limits saved.'))}>
      <div class="buttons">
        <label for="idle">Ends when not used for</label>
        <select id="idle" bind:value={idle}>{#each choices(here.idle_minutes) as it (it)}<option value={it}>{minutes(it)}</option>{/each}</select>
      </div>
      <div class="buttons">
        <label for="max">Ends in any case after</label>
        <select id="max" bind:value={max}>{#each choices(here.max_minutes) as it (it)}<option value={it}>{minutes(it)}</option>{/each}</select>
        {#if idle !== here.idle_minutes || max !== here.max_minutes}<button>Save</button>{/if}
      </div>
    </form>
    </More>
    {#if desk.desktop?.shortcut === 'taken'}
      <p class="box warned"><b class="warn">{KILL} does not work.</b> Another program uses it. Close that program, or stop sessions with the Stop buttons.</p>
    {:else if desk.desktop?.shortcut === 'unsupported'}
      <p>This desktop does not let Punch have a shortcut, and other windows may cover the sign that somebody controls this computer. Stop sessions with the Stop buttons.</p>
    {:else}
      <p>Stop every session at once: <kbd>{KILL}</kbd></p>
    {/if}
  </section>

  <section class="settings">
    <h2>History</h2>
    <div class="rows">
      <Switch label="Keep a history" on={now.keep_history} change={(on) => change({ keep_history: on })}>
        Names, sizes and times. Never what is inside. Only on this computer. Files that came without a question are always in it.
      </Switch>
      <Switch label="Record that a chat took place" on={now.chat_log} change={(on) => change({ chat_log: on })}>
        Never the messages.
      </Switch>
    </div>
  </section>

  <section class="settings">
    <h2>About</h2>
    <p>Punch {version}{desk.desktop?.updates === 'off' ? '. It cannot look for updates yet, because nobody signs them yet.' : ''}</p>
    <div class="buttons">
      <button onclick={() => desk.go('guide')}>How it works</button>
      {#if desk.desktop && desk.desktop.updates !== 'off'}
        <button aria-disabled={looking} onclick={look}>{looking ? 'Looking' : 'Look for updates'}</button>
      {/if}
    </div>
    {#if desk.desktop && desk.desktop.updates !== 'off'}
      <div class="rows">
        <Switch label="Look for updates by itself" on={now.look_for_updates} change={(on) => change({ look_for_updates: on })}>
          After each start and once a day. GitHub then sees the IP address of this computer. Punch installs nothing without asking.
        </Switch>
      </div>
    {/if}
    <More title="Keyboard"><dl>{#each shortcuts as [key, does] (key)}<dt><kbd>{key}</kbd></dt><dd>{does}</dd>{/each}</dl></More>
  </section>
</div>
</div>
{:else}
  <p>Reading the settings</p>
{/if}

<style>
  .spread { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .stack { gap: 2.5rem; }
  @container app (max-width: 52rem) { .spread { grid-template-columns: minmax(0, 1fr); } }
  .line { display: flex; gap: 0.75rem; }
  dl { gap: 0.625rem 1rem; align-items: baseline; }
</style>
