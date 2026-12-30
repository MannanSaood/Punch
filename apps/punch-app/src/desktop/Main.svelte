<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { visible } from '../shared/format.ts'
  import type { Kind } from '../shared/types.ts'
  import { Desk, keys, KILL, provide, type Page } from './desk.svelte.ts'
  import './desktop.css'
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import Icon from './Icon.svelte'
  import type { IconName } from './icons.ts'
  import Name from './Name.svelte'
  import Chat from './pages/Chat.svelte'
  import Device from './pages/Device.svelte'
  import Devices from './pages/Devices.svelte'
  import Guide from './pages/Guide.svelte'
  import History from './pages/History.svelte'
  import Home from './pages/Home.svelte'
  import Network from './pages/Network.svelte'
  import Pair from './pages/Pair.svelte'
  import Ports from './pages/Ports.svelte'
  import Send from './pages/Send.svelte'
  import SessionPage from './pages/Session.svelte'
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
    ['home', 'Home', 'home'], ['devices', 'Devices', 'devices'], ['ports', 'Ports', 'port'],
    ['terminal', 'Terminal', 'terminal'], ['chat', 'Chat', 'chat'], ['history', 'History', 'history'],
    ['settings', 'Settings', 'settings'],
  ]
  const icon: Record<Kind, IconName> = {
    open: 'code', send: 'send', receive: 'receive', share_port: 'port', use_port: 'port', chat: 'chat',
    terminal: 'terminal', hosted_terminal: 'terminal', pair: 'devices',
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
    if (!hosted) {
      if (desk.place.page === 'watch') desk.go('terminal')
      return
    }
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

  // The mark of the sidebar goes to the page that is open.
  let bar = $state<HTMLElement>()
  let mark = $state<{ top: number; height: number }>()
  $effect(() => {
    if (!bar) return
    void desk.section
    const place = () => {
      const it = bar!.querySelector<HTMLElement>('[aria-current]')
      mark = it ? { top: it.offsetTop, height: it.offsetHeight } : undefined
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
    const { page } = desk.place
    if (page === 'send') return desk.go('home')
    if (page !== desk.section) desk.go(desk.section)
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
    const page = nav[Number(event.key) - 1]
    if (page) desk.go(page[0])
    else if (event.key === ',') desk.go('settings')
    else if (event.key === 'o') void desk.pick('')
    else if (event.key === 'e') desk.enterCode()
    else return
    event.preventDefault()
  }
</script>

<svelte:window onkeydown={key} />

<p class="sr" aria-live="polite">{desk.said}</p>
<div class="app">
  {#if desk.hosted}
    <section class="host" data-part aria-label="Someone controls this computer">
      <i class="dot"></i>
      <span>{#if desk.hosted.peer}<Name text={desk.hosted.peer.name} />{:else}Somebody{/if} controls this computer</span>
      <span class="time">{duration((now - Date.parse(desk.hosted.since)) / 1000)}</span>
      <span class="grow"></span>
      {#if desk.place.page !== 'watch'}<button onclick={() => desk.go('watch')}>Watch</button>{/if}
      <button aria-label="Stop the terminal of this computer" onclick={() => desk.stop(desk.hosted!)}>Stop</button>
      {#if desk.desktop?.shortcut === 'works'}<kbd>{KILL}</kbd>
      {:else if desk.desktop?.shortcut === 'taken'}<span>{KILL} is used by another program. Stop it here.</span>{/if}
    </section>
  {/if}
  {#if desk.ready && !punch.online}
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
      {#if mark}<i class="here" style:height="{mark.height}px" style:transform="translateY({mark.top}px)"></i>{/if}
      {#each nav as [page, text, name], index (page)}
        {#if page === 'history'}<hr />{/if}
        <button aria-current={desk.section === page ? 'page' : undefined} title="{text} ({keys(String(index + 1))})" onclick={() => desk.go(page)}>
          <Icon {name} /><span>{text}</span>
        </button>
      {/each}
      {#if desk.here}
        <p class="me" title="How other devices see this computer">
          <Shape is={formOf(desk.here.name)} size={2.25} alive /><span class="note"><Name text={desk.here.name} /></span>
        </p>
      {/if}
    </nav>
    <main class="page" id="page" data-part>
      {#key desk.place.page === 'chat' ? 'chat' : `${desk.place.page} ${desk.place.id ?? ''}`}
        <div class={desk.place.page === 'home' ? 'home' : 'stack'}>
          {#if desk.place.page === 'home'}<Home />
          {:else if desk.place.page === 'send'}<Send />
          {:else if desk.place.page === 'guide'}<Guide />
          {:else if desk.place.page === 'session'}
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

  {#if desk.active.length}
    <section class="active" aria-label="Active now" data-part>
      <h2 class="sr">Active now</h2>
      <ul class="rows">
        {#each desk.active as it (it.id)}
          <li class="row">
            <Icon name={icon[it.kind]} />
            <div class="grow">
              {#if it.kind === 'terminal'}<span>{title(it)}</span>
              {:else}
                <button class={['link', { warn: it.kind === 'hosted_terminal' }]} onclick={() => (it.kind === 'hosted_terminal' && it.id === hosted ? desk.go('watch') : desk.go('session', it.id))}>{title(it)}</button>
              {/if}
              <span class="note">{#if it.peer && it.state.is !== 'calling'}<Name text={it.peer.name} />{', '}{/if}{status(it)}</span>
            </div>
            {#if it.progress && it.progress.total}<span class="note">{Math.floor((it.progress.done / it.progress.total) * 100)}%</span>{/if}
            <button aria-label="Stop: {title(it)}" onclick={() => desk.stop(it)}>Stop</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>
{#if punch.dragging}
  <div class="drop"><Shape turns={['cookie', 'clover', 'sun', 'gem']} size={6}><Icon name="send" /></Shape><p class="big">Drop to send</p><p>You choose who gets it next. Nothing is sent yet.</p></div>
{/if}
{#if desk.toast}<p class="toast">{desk.toast}</p>{/if}

<style>
  .big { font: 700 1.5rem var(--display); }
</style>
