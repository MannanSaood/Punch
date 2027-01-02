<script lang="ts">
  import * as api from '../shared/api.ts'
  import { isOver, size, visible } from '../shared/format.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import type { Past } from '../shared/types.ts'
  import { punch, run } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let past = $state<Past[]>()
  const load = () => run(async () => (past = await api.history()))
  // Again whenever something ends.
  const over = $derived(punch.sessions.filter(isOver).length)
  $effect(() => {
    void over
    void load()
  })

  const days = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'long', year: 'numeric' })
  const time = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' })
  function day(it: Past) {
    const at = new Date(it.ended)
    const ago = (count: number) => new Date(Date.now() - count * 86_400_000).toDateString()
    if (at.toDateString() === ago(0)) return say.history.today
    return at.toDateString() === ago(1) ? say.history.yesterday : days.format(at)
  }
  const groups = $derived.by(() => {
    const all: { day: string; past: Past[] }[] = []
    for (const it of past ?? []) {
      const name = day(it)
      if (all.at(-1)?.day !== name) all.push({ day: name, past: [] })
      all.at(-1)!.past.push(it)
    }
    return all
  })

  function lasted(it: Past) {
    const seconds = Math.max(1, Math.round((Date.parse(it.ended) - Date.parse(it.began)) / 1000))
    if (seconds < 60) return say.history.seconds(seconds)
    if (seconds < 3600) return say.history.minutes(Math.floor(seconds / 60))
    const minutes = Math.floor((seconds % 3600) / 60)
    return say.history.hours(Math.floor(seconds / 3600)) + (minutes ? ` ${say.history.minutes(minutes)}` : '')
  }

  const used = (it: Past) => lasted(it) + (it.traffic ? `, ${size(it.traffic)}` : '')

  function title(it: Past) {
    const [first] = it.files
    if (first) return visible(first.name) + (it.files.length > 1 ? ` ${say.history.more(it.files.length - 1)}` : '')
    if (it.port) return say.history.port(it.port)
    if (it.kind === 'chat') return say.history.chat
    if (it.kind === 'pair') return say.history.paired
    if (it.kind === 'send_clipboard' || it.kind === 'receive_clipboard') return say.clipboard
    if (it.kind === 'pointer') return say.device.touchpad
    if (it.kind === 'hosted_phone' || it.kind === 'tv') return say.screen.title
    return it.kind === 'terminal' || it.kind === 'hosted_terminal' ? say.history.terminal : say.home.receive
  }

  function what(it: Past) {
    const name = it.guest ? `\u201c${visible(it.guest)}\u201d` : visible(it.device)
    const total = size(it.files.reduce((sum, file) => sum + file.size, 0))
    const from = (words: (name: string) => string) => (name ? words(name) : say.history.withCode)
    if (it.kind === 'send') return `${say.history.sent(from(say.history.toName))}, ${total}`
    if (it.kind === 'receive') return [say.history.received(from(say.history.fromName)), total, it.unattended ? say.history.unasked : ''].filter(Boolean).join(', ')
    if (it.kind === 'share_port') return `${say.history.portShared} ${from(say.history.toName)}, ${used(it)}`
    if (it.kind === 'use_port') return `${say.history.portUsed} ${from(say.history.fromName)}, ${used(it)}`
    if (it.kind === 'terminal' || it.kind === 'pointer' || it.kind === 'tv') return `${from(say.history.onName)}, ${lasted(it)}`
    if (it.kind === 'send_clipboard') return say.history.sent(from(say.history.toName))
    if (it.kind === 'receive_clipboard') return say.history.received(from(say.history.fromName))
    if (it.kind === 'pair') return from(say.history.withName)
    return `${from(say.history.withName)}, ${lasted(it)}`
  }

  const icons: Partial<Record<Past['kind'], IconName>> = { send: 'up', receive: 'down', share_port: 'port', use_port: 'port', chat: 'chat', pair: 'devices', terminal: 'terminal', hosted_terminal: 'terminal', pointer: 'pointer', send_clipboard: 'clipboard', receive_clipboard: 'clipboard' }
  const end = (it: Past) =>
    [
      time.format(new Date(it.ended)),
      it.connection === 'direct' ? say.history.direct : it.connection === 'relay' ? say.history.relay : '',
      say.history.outcome[it.outcome],
    ].filter(Boolean).join(', ')

  const clear = () =>
    run(async () => {
      if (await api.askClearHistory()) await load()
    })
</script>

<Step title={say.history.title}>
  <div class="scroll">
    {#if past && !past.length}
      <div class="center stack"><Shape is="flower" look="soft" size={7} alive><Icon name="history" size={40} weight={1.2} /></Shape><p class="t2">{say.history.empty}</p></div>
    {:else if past}
      {#each groups as group (group.day)}
        <section>
          <h2 class="lab" style="padding-top:18px">{group.day}</h2>
          <ul>
            {#each group.past as it}
              <li class="item">
                <span class="ic"><Icon name={icons[it.kind] ?? 'file'} size={20} /></span>
                <div class="g">
                  <p class="name">{title(it)}</p>
                  <p class="n t2">{what(it)}</p>
                  <p class="n t2">{end(it)}</p>
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/each}
      <button class="btn quiet" style="margin-top:20px" onclick={clear}>{say.history.clear}</button>
    {/if}
  </div>
</Step>
