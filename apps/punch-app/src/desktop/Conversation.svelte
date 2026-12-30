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

<p class="note">{running ? `${connection(session) || 'Connected'}. Messages are gone when you quit Punch.` : status(session)}</p>
{#if messages.length}
  <ol class="messages" role="log" aria-label="Messages" aria-live="polite">
    {#each messages as message, index (index)}
      <li class={{ mine: message.mine }}>
        <time datetime={message.time}>{time(message.time)}</time>
        <p><span class="sr">{message.mine ? 'You' : other}: </span>{message.text}</p>
      </li>
    {/each}
  </ol>
{:else if running}
  <p class="lead">No messages yet.</p>
{/if}
{#if running}
  <form onsubmit={submit}>
    <input class="input" aria-label="Message" bind:value={text} autocomplete="off" placeholder="Message" />
    <button class="main">Send</button>
  </form>
{/if}
<div bind:this={end}>
  {#if isOver(session)}
    <button onclick={() => desk.leave(session)}>Close</button>
  {:else}
    <button onclick={() => desk.stop(session)}>Leave the chat</button>
  {/if}
</div>

<style>
  .messages { display: grid; gap: 0.75rem; }
  li { display: grid; grid-template-columns: 3.25rem minmax(0, 1fr); gap: 0 0.75rem; }
  time { color: var(--text-3); font-size: 0.8125rem; padding-top: 0.125rem; }
  li p { border-left: 2px solid var(--line); padding-left: 0.625rem; overflow-wrap: anywhere; white-space: pre-wrap; }
  li.mine p { border-color: var(--text); }
  form { display: flex; gap: 0.75rem; }
</style>
