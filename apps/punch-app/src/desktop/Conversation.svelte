<script lang="ts">
  // One chat. Plain text: links are not links, and nothing is markup.
  import { say } from '../shared/api.ts'
  import { connection, isOver } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import { status, time, who } from './words.ts'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  let text = $state('')
  let end = $state<HTMLElement>()
  const other = $derived(who(session, 'The other device'))
  const messages = $derived(desk.punch.messages[session.id] ?? [])
  const running = $derived(session.state.is === 'running' || session.state.is === 'trying')

  $effect(() => {
    void messages.length
    end?.scrollIntoView({ block: 'nearest' })
  })

  async function submit(event: SubmitEvent) {
    event.preventDefault()
    if (!text.trim()) return
    const said = await desk.run(async () => {
      await say(session.id, text)
      return true
    })
    if (said) text = ''
  }
</script>

<div class="talk">
  <div class="top">
    <p class="note">{running ? connection(session) || 'Connected' : status(session)}</p>
    {#if isOver(session)}
      <button onclick={() => desk.leave(session)}>Close</button>
    {:else}
      <button onclick={() => desk.stop(session)}>Leave the chat</button>
    {/if}
  </div>
  {#if messages.length}
    <ol class="messages" role="log" aria-label="Messages" aria-live="polite">
      {#each messages as message, index (index)}
        <li class={{ mine: message.mine }}>
          <p><span class="sr">{message.mine ? 'You' : other}: </span>{message.text}</p>
          <time datetime={message.time}>{time(message.time)}</time>
        </li>
      {/each}
    </ol>
  {:else if running}
    <p class="lead none">Messages are gone when you quit Punch.</p>
  {/if}
  {#if running}
    <form onsubmit={submit}>
      <input class="input" aria-label="Message" bind:value={text} autocomplete="off" placeholder="Message" />
      <button class="main large">Send</button>
    </form>
  {/if}
  <i bind:this={end}></i>
</div>

<style>
  .talk { flex: 1 0 auto; display: flex; flex-direction: column; gap: 1rem; min-width: 0; }
  .top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1rem; }
  .none { margin: auto; }
  .messages { flex: 1; display: grid; align-content: end; gap: 0.75rem; }
  li { display: grid; gap: 0.125rem; justify-items: start; min-width: 0; }
  time { color: var(--text-3); font-size: 0.8125rem; padding-inline: 0.25rem; }
  li p { max-width: 80%; padding: 0.5rem 0.9375rem; border-radius: 1.25rem 1.25rem 1.25rem 0.375rem; background: var(--raised); overflow-wrap: anywhere; white-space: pre-wrap; transform-origin: 0 100%; animation: pop 0.5s var(--spring); }
  li.mine { justify-items: end; }
  li.mine p { background: var(--text); color: var(--bg); border-radius: 1.25rem 1.25rem 0.375rem 1.25rem; transform-origin: 100% 100%; }
  @keyframes pop { from { transform: scale(0.7); opacity: 0; } }
  form { display: flex; gap: 0.5rem; }
  .input { min-height: 3.5rem; padding-inline: 1.5rem; border-radius: 1.75rem; }
  .input:focus { border-radius: 1.75rem; }
</style>
