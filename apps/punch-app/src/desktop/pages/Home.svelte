<script lang="ts">
  import { showSaved } from '../../shared/api.ts'
  import type { Kind } from '../../shared/types.ts'
  import { formOf } from '../../shared/alive/body.ts'
  import { seen } from '../../shared/alive/guide.svelte.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import Wall from '../../shared/alive/Wall.svelte'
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
  let letters = $state(0)
  const own = $derived(desk.here ? formOf(desk.here.name) : 'circle')
  const known = seen()
  const first = $derived(!known && desk.past?.length === 0 && !desk.punch.devices.length)
  const arrived = $derived(
    desk.punch.sessions.filter((it) => it.kind === 'receive' && it.state.is === 'done' && it.saved.length).toReversed(),
  )
  const icon: Record<Kind, IconName> = {
    open: 'code', send: 'send', receive: 'receive', share_port: 'port', use_port: 'port', chat: 'chat',
    terminal: 'terminal', hosted_terminal: 'terminal', pair: 'devices',
  }
</script>

<h1 class="sr" id="title" tabindex="-1">Home</h1>
{#if first}
  <button class="hello" onclick={() => desk.go('guide')}>
    <Shape turns={['triangle', 'cookie', 'pill', 'clover']} each={1.6} size={2.5}><Icon name="play" /></Shape>
    <span class="grow"><b>See how it works</b><span class="note">Five clicks, no account</span></span>
    <Icon name="next" />
  </button>
{/if}
<div class="halves">
  <section class="touch" aria-labelledby="home-send">
    <Shape is="cookie" size={4.5} alive><Icon name="send" /></Shape>
    <div>
      <h2 class="title" id="home-send">Send</h2>
      <p class="lead">Drop files anywhere in this window, or choose them.</p>
    </div>
    <div class="buttons"><button class="main" onclick={() => desk.pick('')}>Choose files</button><kbd>{keys('O')}</kbd></div>
  </section>
  <!-- The logo at full size. It opens with every character of a code. -->
  <div class="wall"><Wall tall mine={own} open={desk.punch.dragging ? 0.9 : letters * 0.09} push={letters} /></div>
  <section class="touch" aria-labelledby="home-receive">
    <Shape is="clover" look="soft" size={4.5} alive><Icon name="receive" /></Shape>
    <h2 class="title" id="home-receive">Receive</h2>
    <CodeField bind:letters />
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
  .halves { display: grid; grid-template-columns: minmax(0, 1fr) clamp(6rem, 14cqi, 9rem) minmax(0, 1fr); min-height: 24rem; }
  .halves section { display: flex; flex-direction: column; gap: 1rem; padding: 1.5rem; border-radius: 2rem; background: var(--card); }
  .halves section > :global(.shape) { margin-bottom: auto; }
  .halves section :global(.shape .icon) { width: 1.875rem; height: 1.875rem; }
  .halves .title { font-size: 2.125rem; line-height: 1.15; }
  .halves section :global(form) { width: 100%; }
  .wall { min-height: 0; display: grid; align-items: center; }
  .hello { display: flex; align-items: center; justify-content: flex-start; gap: 1rem; width: 100%; margin-bottom: 0.625rem; padding: 0.75rem 1rem; border-radius: 1.5rem; background: var(--card); text-align: left; }
  .hello .grow { flex: 1; min-width: 0; display: grid; overflow-wrap: anywhere; }
  .hello .note { font-weight: 400; }
  .recent { margin-top: 1.75rem; }
  @container app (max-width: 40rem) {
    .halves { grid-template-columns: minmax(0, 1fr); min-height: 0; gap: 0.625rem; }
    .wall { display: none; }
  }
</style>
