<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { isOver, visible } from '../shared/format.ts'
  import type { Kind } from '../shared/types.ts'
  import { Desk, keys, KILL, provide, type Page } from './desk.svelte.ts'
  import './desktop.css'
  import Cog from './Cog.svelte'
  import Icon from './Icon.svelte'
  import type { IconName } from './icons.ts'
  import Name from './Name.svelte'
  import Chat from './pages/Chat.svelte'
  import Device from './pages/Device.svelte'
  import Devices from './pages/Devices.svelte'
  import Group from './pages/Group.svelte'
  import Guide from './pages/Guide.svelte'
  import History from './pages/History.svelte'
  import Home from './pages/Home.svelte'
  import Network from './pages/Network.svelte'
  import Pair from './pages/Pair.svelte'
  import Ports from './pages/Ports.svelte'
  import Send from './pages/Send.svelte'
  import SessionPage from './pages/Session.svelte'
  import Several from './pages/Several.svelte'
  import Settings from './pages/Settings.svelte'
  import Terminal from './pages/Terminal.svelte'
  import Watch from './pages/Watch.svelte'
  import { setTextSize, textKey } from './scale.ts'
  import { duration, sentence, status, title, who } from './words.ts'

  const desk = new Desk()
  provide(desk)
  const { punch } = desk
  let now = $state(Date.now())

  const nav: [Page, string, IconName][] = [
    ['home', 'Home', 'home'], ['devices', 'Devices', 'devices'], ['history', 'History', 'history'],
    ['settings', 'Settings', 'settings'],
  ]
  /** With Ctrl and a number. */
  const quick: Page[] = ['home', 'devices', 'ports', 'terminal', 'chat', 'history', 'settings']
  const icon: Record<Kind, IconName> = {
    collect: 'receive', hand_out: 'send',
    open: 'code', send: 'send', receive: 'receive', share_port: 'port', use_port: 'port', chat: 'chat',
    terminal: 'terminal', hosted_terminal: 'terminal', media: 'play', pointer: 'computer', hosted_pointer: 'computer', phone: 'phone', hosted_phone: 'phone', tv: 'phone', pair: 'devices',
    send_clipboard: 'clipboard', receive_clipboard: 'clipboard',
  }
  /** Pages that show who can be reached now. */
  const ASKS: Page[] = ['devices', 'device', 'send', 'ports', 'terminal']

  onMount(() => {
    void desk.run(async () => {
      await punch.start()
      desk.ready = true
    })
    void desk.loadHere()
    void desk.loadDesktop()
    void desk.settle()
    // The menu of the tray leads here.
    const menu = (event: Event) => lead((event as CustomEvent<string>).detail)
    window.addEventListener('punch-go', menu)
    return () => window.removeEventListener('punch-go', menu)
  })

  function lead(where: string) {
    if (where === 'send') void desk.pick('')
    else if (where === 'receive') desk.enterCode()
    else if (where === 'watch' && desk.hosted) desk.go('watch')
  }

  $effect(() => desk.follow())

  let network = $state(navigator.onLine)
  // Without a paired device nobody asks the server, so that says nothing then.
  const offline = $derived(!network || (!punch.online && punch.devices.length > 0))

  /** What runs somewhere else. The open page shows its own. */
  const elsewhere = $derived.by(() => {
    const { page, id } = desk.place
    const other = page === 'chat' ? (desk.device() ?? punch.devices[0])?.id : undefined
    return desk.active.filter((it, index, all) => it.id !== id && !(it.group && (it.group === id || all.findIndex((one) => one.group === it.group) < index)) && it.id !== hosted && !(other && it.kind === 'chat' && it.peer?.id === other))
  })

  // A session that ends takes its buttons with it, and maybe the focus.
  $effect(() => {
    void desk.active.length
    void desk.settle()
  })

  // Files that were dropped, or came from the menu of another program.
  let picked = 0
  $effect(() => {
    const more = punch.picked.length > picked
    picked = punch.picked.length
    // Somebody who sends files with the code of a group chooses them on that page.
    const session = untrack(() => desk.place.page === 'session' && desk.session())
    if (more && session && session.state.is === 'joining' && !session.group) return
    if (more && desk.place.page !== 'send') desk.go('send')
  })

  $effect(() => {
    if (!ASKS.includes(desk.place.page) || !punch.online) return
    void desk.loadReachable()
    const timer = setInterval(() => void desk.loadReachable(), 15_000)
    return () => clearInterval(timer)
  })

  const hosted = $derived(desk.hosted?.id)
  $effect(() => {
    if (desk.place.page === 'watch' && !desk.hosted) desk.go('terminal')
    if (!hosted) return
    const other = desk.session(hosted)
    desk.say(`${other ? who(other, 'Somebody') : 'Somebody'} controls this computer now.`)
    const tick = () => {
      now = Date.now()
      void desk.loadDesktop()
    }
    tick()
    const timer = setInterval(tick, 1000)
    return () => clearInterval(timer)
  })

  // The mark at the side rolls to the page that is open.
  let bar = $state<HTMLElement>()
  let mark = $state<{ top: number }>()
  $effect(() => {
    if (!bar) return
    void desk.section
    const place = () => {
      const it = bar!.querySelector<HTMLElement>('[aria-current]')
      mark = it ? { top: it.offsetTop } : undefined
    }
    void tick().then(place)
    // Larger text makes the buttons higher.
    const sizes = new ResizeObserver(place)
    for (const it of bar.querySelectorAll('button')) sizes.observe(it)
    return () => sizes.disconnect()
  })

  function parts() {
    return [...document.querySelectorAll<HTMLElement>('[data-part]')]
  }

  function next(back: boolean) {
    const all = parts()
    const at = all.findIndex((it) => it.contains(document.activeElement))
    const to = all[(at + (back ? -1 : 1) + all.length) % all.length]
    const inside = to?.querySelector<HTMLElement>('[aria-current], #title') ?? to?.querySelector<HTMLElement>('button')
    inside?.focus()
  }

  function back() {
    const group = desk.place.page === 'session' && desk.session()?.group
    if (group) desk.go('several', group)
    else if (desk.above !== desk.place.page) desk.go(desk.above)
  }

  function key(event: KeyboardEvent) {
    if (event.defaultPrevented) return
    const size = textKey(event)
    if (size) {
      event.preventDefault()
      setTextSize(size)
      return desk.tell(`Text size ${size} %`)
    }
    if (event.key === 'F6') {
      event.preventDefault()
      return next(event.shiftKey)
    }
    if (event.key === 'Escape') return back()
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return
    const page = quick[Number(event.key) - 1]
    if (page) desk.go(page)
    else if (event.key === ',') desk.go('settings')
    else if (event.key === 'o') void desk.pick('')
    else if (event.key === 'e') desk.enterCode()
    else return
    event.preventDefault()
  }
</script>

<svelte:window onkeydown={key} ononline={() => (network = true)} onoffline={() => (network = false)} />

<p class="sr" aria-live="polite">{desk.said}</p>
<div class="app">
  {#if desk.controllers.length}
    <section class="host" data-part aria-label="Someone controls this computer">
      <i class="dot"></i>
      <span>{#each desk.controllers as it, number (it.id)}{number ? ' and ' : ''}{#if it.peer}<Name text={it.peer.name} />{:else}Somebody{/if}{/each} {desk.controllers.length > 1 ? 'control' : 'controls'} this computer</span>
      <span class="time">{duration((now - Date.parse(desk.controllers[0]!.since)) / 1000)}</span>
      <span class="grow"></span>
      {#if desk.place.page !== 'watch' && desk.hosted}<button onclick={() => desk.go('watch')}>Watch</button>{/if}
      <button aria-label="Stop the control of this computer" onclick={() => desk.controllers.forEach((it) => desk.stop(it))}>Stop</button>
      {#if desk.desktop?.shortcut === 'works'}<kbd>{KILL}</kbd>
      {:else if desk.desktop?.shortcut === 'taken'}<span>{KILL} is used by another program. Stop it here.</span>{/if}
    </section>
  {/if}
  {#if desk.ready && offline}
    <div class="notice" role="status">
      <Icon name="offline" />
      <p><b>You are offline.</b> New codes and pairing need a connection. History and settings still work.</p>
    </div>
  {/if}
  {#if punch.questions.length}
    <div class="notice" role="status"><p><b>Punch asks you something</b> in a window of its own.</p></div>
  {/if}
  {#if desk.failure}
    <div class="notice" role="alert">
      <p class="name">{visible(desk.failure)}</p>
      <button class="square" aria-label="Close this message" onclick={() => { desk.failure = ''; void desk.settle() }}><Icon name="close" /></button>
    </div>
  {/if}
  {#if punch.problems.length}
    <div class="notice" role="alert">
      <p class="name">{punch.problems.map((it) => visible(sentence(it.message))).join(' ')}</p>
      <button class="square" aria-label="Close this message" onclick={() => { punch.problems = []; void desk.settle() }}><Icon name="close" /></button>
    </div>
  {/if}

  <div class="body">
    <nav class="nav" aria-label="Main" data-part bind:this={bar}>
      <div class="items">
        {#if mark}<span class="here" style:transform="translateY({mark.top}px)"><Cog size={3.5} look="light" roll={mark.top} /></span>{/if}
        {#each nav as [page, text, name] (page)}
          <button aria-current={desk.section === page ? 'page' : undefined} title="{text} ({keys(String(quick.indexOf(page) + 1))})" onclick={() => desk.go(page)}>
            <Icon {name} /><span class="sr">{text}</span>
          </button>
        {/each}
      </div>
    </nav>
    <main class="page" id="page" data-part>
      {#key desk.place.page === 'chat' ? 'chat' : `${desk.place.page} ${desk.place.id ?? ''}`}
        <div class={desk.place.page === 'home' ? 'home' : 'stack'}>
          {#if desk.place.page === 'home'}<Home />
          {:else if desk.place.page === 'send'}<Send />
          {:else if desk.place.page === 'guide'}<Guide />
          {:else if desk.place.page === 'several' && desk.host()}<Group host={desk.host()!} />
          {:else if desk.place.page === 'several' && desk.together().length}<Several all={desk.together()} />
          {:else if desk.place.page === 'session' || desk.place.page === 'several'}
            {const session = $derived(desk.session())}
            {#if session}<SessionPage {session} />
            {:else}
              <h1 id="title" tabindex="-1">{desk.gone(desk.place.id) ? 'This is not here any more' : 'Starting'}</h1>
              <div><button onclick={() => desk.go('home')}>Home</button></div>
            {/if}
          {:else if desk.place.page === 'devices'}<Devices />
          {:else if desk.place.page === 'device'}
            {const device = $derived(desk.device())}
            {#if device}<Device {device} />
            {:else}
              <h1 id="title" tabindex="-1">This device is not paired any more</h1>
              <div><button onclick={() => desk.go('devices')}>All devices</button></div>
            {/if}
          {:else if desk.place.page === 'pair'}<Pair />
          {:else if desk.place.page === 'ports'}<Ports />
          {:else if desk.place.page === 'terminal'}<Terminal />
          {:else if desk.place.page === 'watch'}{#if desk.hosted}<Watch session={desk.hosted} {now} />{/if}
          {:else if desk.place.page === 'chat'}<Chat />
          {:else if desk.place.page === 'history'}<History />
          {:else if desk.place.page === 'settings'}<Settings />
          {:else}<Network />{/if}
        </div>
      {/key}
    </main>
  </div>

  {#if elsewhere.length}
    <section class="active" aria-label="Active now" data-part>
      <h2 class="sr">Active now</h2>
      <ul class="pills">
        {#each elsewhere as it (it.id)}
          <li>
            <Icon name={icon[it.kind]} />
            <div class="grow">
              {#if it.kind === 'terminal' || it.kind === 'hosted_pointer'}<span>{title(it)}</span>
              {:else}
                {const several = $derived(it.group ? desk.together(it.group) : [])}
                {const host = $derived(it.group ? desk.host(it.group) : undefined)}
                {#if it.group}<button class="link" onclick={() => desk.go('several', it.group!)}>{host ? title(host) : `${title(it)} to ${several.length} devices`}</button>
                {:else}<button class={['link', { warn: it.kind === 'hosted_terminal' }]} onclick={() => (it.kind === 'hosted_terminal' && it.id === hosted ? desk.go('watch') : desk.go('session', it.id))}>{title(it)}</button>{/if}
              {/if}
            </div>
            {#if !it.group && it.progress && it.progress.total}<span class="note">{Math.floor((it.progress.done / it.progress.total) * 100)}%</span>{/if}
            <button class="square" aria-label="Stop: {title(it)}" title="{status(it)}. Stop it" onclick={() => (it.group ? desk.active.filter((one) => one.group === it.group) : [it]).forEach((one) => desk.stop(one))}><Icon name="close" /></button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
{#if punch.dragging && desk.place.page !== 'home'}
  <div class="drop"><Cog size={20} look="light"><Icon name="up" /><p class="big">Drop to send</p><p>Nothing is sent yet.</p></Cog></div>
{/if}
{#if desk.toast}<p class="toast">{desk.toast}</p>{/if}

<style>
  .big { font: 800 1.75rem/1.2 var(--display); }
  .drop :global(.icon) { width: 3rem; height: 3rem; }
</style>
