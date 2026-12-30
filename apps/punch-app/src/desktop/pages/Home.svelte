<script lang="ts">
  import { showSaved } from '../../shared/api.ts'
  import type { Kind } from '../../shared/types.ts'
  import CodeField from '../CodeField.svelte'
  import { keys, useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import type { IconName } from '../icons.ts'
  import { moment, outcome, pastTitle, pastWho } from '../past.ts'
  import { files } from '../words.ts'

  const desk = useDesk()
  $effect(() => {
    void desk.over
    void desk.loadPast()
  })
  const arrived = $derived(
    desk.punch.sessions.filter((it) => it.kind === 'receive' && it.state.is === 'done' && it.saved.length).toReversed(),
  )
  const icon: Record<Kind, IconName> = {
    open: 'code', send: 'send', receive: 'receive', share_port: 'port', use_port: 'port', chat: 'chat',
    terminal: 'terminal', hosted_terminal: 'terminal', pair: 'devices',
  }
</script>

<h1 class="sr" id="title" tabindex="-1">Home</h1>
<div class="halves">
  <section aria-labelledby="home-send">
    <h2 class="title" id="home-send">Send</h2>
    <p class="lead">
      {desk.past?.length === 0
        ? 'Nothing sent yet. Choose a file to make your first code.'
        : 'Drop files anywhere in this window, or choose them.'}
    </p>
    <div class="buttons"><button class="main" onclick={() => desk.pick('')}>Choose files</button><kbd>{keys('O')}</kbd></div>
  </section>
  <div class="wall" aria-hidden="true"><i></i><b></b><i></i></div>
  <section aria-labelledby="home-receive">
    <h2 class="title" id="home-receive">Receive</h2>
    <CodeField />
  </section>
</div>

{#if desk.punch.picked.length}
  <section class="recent stack tight">
    <h2>Not sent yet</h2>
    <div class="row">
      <Icon name="file" />
      <span class="grow name" dir="ltr">{files(desk.punch.picked.map((it) => it.file))}</span>
      <button onclick={() => desk.go('send')}>Choose who gets this</button>
    </div>
  </section>
{/if}
{#if arrived.length}
  <section class="recent stack tight">
    <h2>Just arrived</h2>
    <ul class="rows">
      {#each arrived as it (it.id)}
        <li class="row">
          <Icon name="receive" />
          <div class="grow"><button class="link" onclick={() => desk.go('session', it.id)}>{files(it.files)}</button></div>
          <button onclick={() => desk.run(() => showSaved(it.id, 0))}>Show in folder</button>
        </li>
      {/each}
    </ul>
  </section>
{/if}
{#if desk.past?.length}
  <section class="recent stack tight">
    <h2>Recent</h2>
    <ul class="rows">
      {#each desk.past.slice(0, 3) as it, index (index)}
        <li class="row">
          <Icon name={icon[it.kind]} />
          <div class="grow">
            <span class="name" dir="ltr">{pastTitle(it)}</span>
            <span class="note">{pastWho(it)}. {outcome(it)}</span>
          </div>
          <span class="note">{moment(it.ended)}</span>
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  /* The logo at full size: your side, the wall with its gap, their side. */
  .halves { display: grid; grid-template-columns: minmax(0, 1fr) 1.25rem minmax(0, 1fr); gap: clamp(1rem, 3cqi, 2.25rem); min-height: 21rem; }
  .halves section { display: grid; gap: 1.25rem; align-content: start; padding-top: 4rem; }
  .wall { display: grid; grid-template-rows: 1fr 4.5rem 1fr; }
  .wall i { background: var(--text); }
  .wall i:first-child { border-radius: 0 0 50% 50% / 0 0 0.625rem 0.625rem; }
  .wall i:last-child { border-radius: 50% 50% 0 0 / 0.625rem 0.625rem 0 0; }
  .wall b { position: relative; }
  .wall b::before { content: ''; position: absolute; top: calc(50% - 2px); left: -0.75rem; right: -0.75rem; height: 4px; background: var(--text); }
  .recent { margin-top: 2.25rem; }
  .recent .row { min-height: 2.75rem; }
  @container app (max-width: 34rem) {
    .halves { grid-template-columns: minmax(0, 1fr); min-height: 0; }
    .halves section { padding-top: 0; }
    .wall { grid-template-rows: none; grid-template-columns: 1fr 4.5rem 1fr; height: 1rem; }
    .wall i { border-radius: 0 !important; }
    .wall b::before { left: calc(50% - 2px); right: auto; top: -0.375rem; bottom: -0.375rem; width: 4px; height: auto; }
  }
</style>
