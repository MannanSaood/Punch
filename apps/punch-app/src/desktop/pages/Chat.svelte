<script lang="ts">
  import { chat } from '../../shared/api.ts'
  import { isOver, visible } from '../../shared/format.ts'
  import { formOf } from '../../shared/alive/body.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import Back from '../Back.svelte'
  import Conversation from '../Conversation.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import HaveCode from '../HaveCode.svelte'
  import Icon from '../Icon.svelte'
  import { isPhone, status, who } from '../words.ts'

  const desk = useDesk()
  const chats = $derived(desk.punch.sessions.filter((it) => it.kind === 'chat').toReversed())
  const open = $derived(chats.filter((it) => !isOver(it)))
  // The device that was chosen, or the first one.
  const device = $derived(desk.device() ?? desk.punch.devices[0])
  const own = $derived(chats.filter((it) => it.peer?.id === device?.id))
  const session = $derived(own.find((it) => !isOver(it)) ?? own.find((it) => desk.punch.messages[it.id]?.length))
  const talking = $derived(session && ['running', 'trying'].includes(session.state.is))
</script>

<Back to="home" label="Home" title="Chat" />
<div class="spread fill">
  <div class="stack top">
    <ul class="people" aria-label="Chat with">
      {#each desk.punch.devices as it (it.id)}
        <li>
          <button aria-pressed={it.id === device?.id} onclick={() => desk.go('chat', it.id, false)}>
            <Shape is={formOf(it.name)} look={it.id === device?.id ? 'full' : 'soft'} size={5} alive={it.id === device?.id}><Icon name={isPhone(it.platform) ? 'phone' : 'computer'} /></Shape>
            <span class="name">{visible(it.name)}</span>
          </button>
        </li>
      {/each}
      <li>
        <button onclick={() => desk.begin(() => chat({ with: 'code' }))}>
          <Shape is="circle" look="soft" size={5}><Icon name="code" /></Shape>Someone with a code
        </button>
      </li>
    </ul>
    {#each open.filter((it) => !it.peer) as it (it.id)}
      <div><button class="link" onclick={() => desk.go('session', it.id)}>Chat with {who(it, 'someone with a code')}</button> <span class="note">{status(it)}</span></div>
    {/each}
    <HaveCode button="Join the chat" />
  </div>

  {#if session && (talking || isOver(session))}
    <div class="stack talk">
      <Conversation {session} />
      {#if device && isOver(session)}{@render begin()}{/if}
    </div>
  {:else}
    <div class="scene">
      {#if session}
        <Shape turns={['cookie', 'pill', 'clover', 'gem']} each={1} size={15}><Icon name="chat" /></Shape>
        <p>{status(session)}</p>
        <button class="large" onclick={() => desk.stop(session)}>Cancel</button>
      {:else if device}
        <Shape is={formOf(device.name)} look="soft" size={15} alive><Icon name="chat" /></Shape>
        {@render begin()}
      {:else}
        <Shape is="cookie" look="soft" size={15} alive><Icon name="chat" /></Shape>
        <p class="lead">Chat with a paired device, or with one person who gets a code.</p>
        <button class="main large" onclick={() => desk.go('pair')}>Pair a device</button>
      {/if}
    </div>
  {/if}
</div>

{#snippet begin()}
  {#if own[0] && own[0] !== session}<p>{status(own[0])}</p>{/if}
  <p class="lead">
    {session ? 'This chat is over.' : ''} Messages are gone when you quit Punch.
  </p>
  <div>
    <button class="main large" onclick={() => device && desk.run(() => chat({ with: 'device', id: device.id }))}>
      {session ? 'Start again' : 'Start a chat'}
    </button>
  </div>
{/snippet}

<style>
  /* Its height is taken from the start, so nothing moves with each message. */
  .spread { flex: 1 0 auto; grid-template-columns: minmax(0, 1fr) minmax(0, 1.9fr); }
  @container app (max-width: 52rem) { .spread { grid-template-columns: minmax(0, 1fr); } }
  .top { gap: 2rem; }
  .people { display: flex; flex-wrap: wrap; gap: 0.5rem; margin-left: -0.5rem; }
  .people button { display: grid; justify-items: center; gap: 0.375rem; width: 7rem; padding: 0.5rem 0.25rem; background: none; color: var(--text-2); border-radius: 1.5rem; }
  .people button:hover, .people [aria-pressed='true'] { color: var(--text); }
  .people .name { max-width: 100%; }
  .talk { align-self: stretch; }
  .scene { gap: 1rem; }
</style>
