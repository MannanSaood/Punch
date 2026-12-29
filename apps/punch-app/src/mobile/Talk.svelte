<script lang="ts">
  import * as api from '../shared/api.ts'
  import { connection, isOver } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { finish, punch, run, stopAndLeave, who } from './app.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { session }: { session: Session } = $props()
  let text = $state('')
  let end: HTMLElement
  const name = $derived(who(session))
  const said = $derived(punch.messages[session.id] ?? [])
  const time = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' })

  $effect(() => {
    void said.length
    end.scrollIntoView({ block: 'end' })
  })

  const send = () =>
    run(async () => {
      if (!text.trim()) return
      await api.say(session.id, text)
      text = ''
    })
</script>

<Step title={say.chat.title}>
  <div class="scroll">
    <div class="talk">
      <p class="n t2">{say.chat.with(name)} {connection(session)}</p>
      <div class="stack" role="log" aria-label={say.chat.messages}>
        {#each said as it}
          <div class={{ mine: it.mine }}>
            <p class="n t2">{it.mine ? say.chat.you : name}, {time.format(new Date(it.time))}</p>
            <p class="said chosen">{it.text}</p>
          </div>
        {/each}
      </div>
      {#if isOver(session)}
        <Problem title={session.state.is === 'stopped' ? say.chat.ended : say.chat.left(name)} text={say.chat.leftNote} />
      {/if}
      <div bind:this={end}></div>
    </div>
  </div>
  {#snippet foot()}
    {#if isOver(session)}
      <button class="btn p" onclick={() => finish(session.id)}>{say.chat.close}</button>
    {:else}
      <form class="row" onsubmit={(event) => { event.preventDefault(); void send() }}>
        <input class="field g" aria-label={say.chat.field} placeholder={say.chat.field} bind:value={text} autocomplete="off" enterkeyhint="send" />
        <button class="btn p s" disabled={!text.trim()}>{say.chat.send}</button>
      </form>
      <button class="btn s" onclick={() => stopAndLeave(session.id)}>{say.chat.end}</button>
    {/if}
  {/snippet}
</Step>
