<script lang="ts">
  import { chat } from '../../shared/api.ts'
  import { isOver, visible } from '../../shared/format.ts'
  import Conversation from '../Conversation.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import { status, who } from '../words.ts'

  const desk = useDesk()
  const chats = $derived(desk.punch.sessions.filter((it) => it.kind === 'chat').toReversed())
  const open = $derived(chats.filter((it) => !isOver(it)))
  // The device that was chosen, or the first one.
  const device = $derived(desk.device() ?? desk.punch.devices[0])
  const own = $derived(chats.filter((it) => it.peer?.id === device?.id))
  const session = $derived(own.find((it) => !isOver(it)) ?? own.find((it) => desk.punch.messages[it.id]?.length))
  const talking = $derived(session && ['running', 'trying'].includes(session.state.is))
</script>

<h1 id="title" tabindex="-1">Chat</h1>
{#if device}
  <div class="tabs" role="group" aria-label="Chat with">
    {#each desk.punch.devices as it (it.id)}
      <button class="name" aria-pressed={it.id === device.id} onclick={() => desk.go('chat', it.id, false)}>{visible(it.name)}</button>
    {/each}
  </div>
  {#if session && (talking || isOver(session))}
    <Conversation {session} />
  {:else if session}
    <p>{status(session)}</p>
    <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
  {/if}
  {#if !session || isOver(session)}
    {#if own[0] && own[0] !== session}<p>{status(own[0])}</p>{/if}
    <p class="lead">
      {session ? 'This chat is over.' : own[0] ? '' : 'No messages yet.'} The other person has to accept a chat. Messages are gone when you
      quit Punch.
    </p>
    <div>
      <button class="main" onclick={() => desk.run(() => chat({ with: 'device', id: device.id }))}>
        {session ? 'Start again' : 'Start a chat'}
      </button>
    </div>
  {/if}
{:else}
  <p class="lead">Chat with a paired device, or with one person who gets a code.</p>
  <div><button class="main" onclick={() => desk.go('pair')}>Pair a device</button></div>
{/if}

<section class="stack tight">
  <h2>With somebody else</h2>
  <p class="note">Makes a code for one person. To join a chat, enter their code on Home.</p>
  <div><button onclick={() => desk.begin(() => chat({ with: 'code' }))}>Make a code</button></div>
  {#if open.some((it) => !it.peer)}
    <ul class="rows">
      {#each open.filter((it) => !it.peer) as it (it.id)}
        <li class="row"><span class="grow"><button class="link" onclick={() => desk.go('session', it.id)}>Chat with {who(it, 'someone with a code')}</button><span class="note">{status(it)}</span></span></li>
      {/each}
    </ul>
  {/if}
</section>
