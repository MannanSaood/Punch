<script lang="ts">
  // One thing that runs or ran, whatever it is.
  import { copy, openPort, retry, showSaved } from '../../shared/api.ts'
  import { size, visible } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import CodeBox from '../CodeBox.svelte'
  import Conversation from '../Conversation.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import FileRow from '../FileRow.svelte'
  import Icon from '../Icon.svelte'
  import Name from '../Name.svelte'
  import Path from '../Path.svelte'
  import Progress from '../Progress.svelte'
  import { files, portName, protocols, sentence, status, title, trouble, who } from '../words.ts'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  const { kind, state: now } = $derived(session)
  const other = $derived(who(session))
  const total = $derived(session.files.reduce((sum, it) => sum + it.size, 0))
  const risky = $derived(session.files.some((it) => it.risk === 'high' || it.disguised))

  const headline = $derived.by(() => {
    switch (now.is) {
      case 'preparing': return kind === 'send' ? 'Checking the file' : 'Starting'
      case 'code':
        return kind === 'pair' ? 'Enter this code on the other device' : 'Give them this code'
      case 'calling': return `Looking for ${other}`
      case 'asking': return `Waiting for ${other}`
      case 'question': return 'Punch asks you'
      case 'lost': return 'The connection was lost'
      case 'done':
        return { send: 'Sent', receive: 'Saved', pair: 'Paired' }[kind as string] ?? 'It ended'
      case 'stopped': return 'Stopped'
      case 'declined': return kind === 'pair' ? 'Pairing stopped' : 'Declined'
      case 'failed': return trouble(now.error, session)
      default: return title(session)
    }
  })
  // Whoever cannot see the screen hears it too.
  $effect(() => {
    desk.say(headline)
    void desk.settle()
  })
  async function sendAgain() {
    await desk.begin(() => retry(session.id))
  }
</script>

{#if kind === 'pair' && now.is !== 'done'}
  <ol class="steps">
    {#each ['Enter the code', 'Compare the words', 'Choose permissions'] as step, index (step)}
      {const here = $derived(now.is === 'question' || now.is === 'asking' ? 1 : 0)}
      <li aria-current={index === here ? 'step' : undefined}>{index + 1}. {step}</li>
    {/each}
  </ol>
{/if}

<h1 id="title" tabindex="-1">
  {#if (now.is === 'calling' || now.is === 'asking') && session.peer}{now.is === 'calling' ? 'Looking' : 'Waiting'} for <Name text={session.peer.name} />
  {:else if (now.is === 'trying' || now.is === 'running') && session.files.length === 1}{kind === 'send' ? 'Sending' : 'Receiving'}
    <Name text={session.files[0]!.name} file />
  {:else if (now.is === 'trying' || now.is === 'running') && session.port}{kind === 'share_port' ? 'Sharing port' : 'Port'} <span class="name">{portName(session.port)}</span>
  {:else}{headline}{/if}
</h1>

{#if now.is === 'preparing'}
  <p class="lead">
    {kind === 'send'
      ? 'Punch reads everything first, so that the other side can check that it arrived unchanged. Large files take a while.'
      : 'This takes a moment.'}
  </p>
  <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
{:else if now.is === 'code'}
  <CodeBox {session} code={now.code}>
    {#if kind === 'send'}For receiving <b class="name">{files(session.files)}</b>, {size(total)}.
    {:else if kind === 'share_port' && session.port}For opening port <b class="name">{portName(session.port)}</b> on another computer.
    {:else if kind === 'pair'}For pairing one device with <b class="name">{visible(desk.here?.name ?? 'this computer')}</b>.
    {:else}For a chat with one person.{/if}
  </CodeBox>
  <p>Waiting for the other device</p>
  {#if kind === 'send'}
    <section class="stack tight">
      <h2>What they get</h2>
      <ul class="rows">{#each session.files as file, index (index)}<FileRow {file} />{/each}</ul>
      <p class="note">The receiver should see the same file fingerprints.</p>
    </section>
    <dl><dt>In a terminal</dt><dd>punch receive {now.code}</dd></dl>
  {:else if kind === 'share_port'}
    <dl><dt>In a terminal</dt><dd>punch forward {now.code}</dd></dl>
  {/if}
{:else if now.is === 'calling'}
  <p class="lead">{session.peer ? 'It has to be on, with Punch open.' : 'Checking the code with the other device.'}</p>
  <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
{:else if now.is === 'asking'}
  <p class="lead">
    {#if kind === 'pair'}Someone has to confirm the words there too. Nothing is paired before that.
    {:else}Someone there has to approve {kind === 'send' ? files(session.files) : 'this'} first.{/if}
  </p>
  <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
{:else if now.is === 'question'}
  <p class="lead">
    {kind === 'pair'
      ? 'Compare the words in the window that opened, face to face or on a call.'
      : 'Answer in the window that opened. Nothing happens before that.'}
  </p>
  <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
{:else if now.is === 'lost'}
  <p class="lead">
    {#if session.progress}{size(session.progress.done)} of {size(session.progress.total)} arrived and is kept.{/if}
    The code still works. Try again on the other device.
  </p>
  <CodeBox {session} code={now.code}>The same code as before.</CodeBox>
{:else if kind === 'chat'}
  <Conversation {session} />
{:else if now.is === 'trying' || now.is === 'running'}
  <Path {session} />
  {#if kind === 'send' || kind === 'receive'}
    {#if now.is === 'running'}<Progress {session} />{/if}
    <p class="note">You can leave this page. It keeps running and stays under Active now.</p>
    <div><button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button></div>
  {:else if kind === 'share_port' && session.port}
    <p class="lead">
      {session.peer ? visible(session.peer.name) : 'The other device'} can use port {session.port.port}
      ({protocols[session.port.protocol]}) and nothing else. This ends when you stop it or quit Punch.
    </p>
    <p>{status(session)}</p>
    <div><button class="main" onclick={() => desk.stop(session)}><Icon name="stop" />Stop sharing</button></div>
  {:else if kind === 'use_port' && session.port}
    {const address = $derived(`localhost:${session.port.local_port}`)}
    {#if session.port.local_port}
      <p class="lead">Programs on this computer can use it at <b>{address}</b>.</p>
      <div class="buttons">
        {#if session.port.protocol !== 'udp'}<button class="main" onclick={() => desk.run(() => openPort(session.id))}>Open in browser</button>{/if}
        <button onclick={() => desk.run(async () => { await copy(address); desk.tell('Address copied.') })}>Copy address</button>
        <button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button>
      </div>
    {:else}
      <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
    {/if}
  {:else}
    <div><button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button></div>
  {/if}
{:else if now.is === 'done'}
  {#if kind === 'send'}
    <p class="lead"><b class="name">{files(session.files)}</b> arrived{session.peer ? ` on ${visible(session.peer.name)}` : ''} unchanged.</p>
    <div class="buttons">
      <button class="main" onclick={() => desk.leave(session)}>Done</button>
      <button onclick={() => desk.pick(session.peer?.id ?? '')}>Send more</button>
    </div>
  {:else if kind === 'receive'}
    <p class="lead">Everything you accepted arrived unchanged.</p>
    <ul class="rows">
      {#each session.saved as name, index (index)}
        <li class="row"><Icon name="file" /><div class="grow"><Name text={name} file /></div>
          <button aria-label="Show {visible(name)} in its folder" onclick={() => desk.run(() => showSaved(session.id, index))}>Show in folder</button></li>
      {/each}
    </ul>
    {#if risky}<p><b class="warn">High risk.</b> Punch never opens files for you.</p>{/if}
    <div><button class="main" onclick={() => desk.leave(session)}>Done</button></div>
  {:else if kind === 'pair' && session.peer}
    <p class="lead">
      <b class="name">{visible(session.peer.name)}</b> is paired. It may do nothing here until you allow it. Punch asks you about
      that in a window of its own.
    </p>
    <div><button class="main" onclick={() => { const id = session.peer!.id; desk.leave(session); desk.go('device', id) }}>See this device</button></div>
  {:else}
    <p class="lead">The other device left.</p>
    <div><button class="main" onclick={() => desk.leave(session)}>Done</button></div>
  {/if}
{:else}
  <div class="stack">
    {#if now.is === 'failed'}
      <p class="lead">{sentence(now.error.message)}</p>
      {#if session.saved.length}<p>These files arrived and are kept: <span class="name">{session.saved.map(visible).join(', ')}</span></p>{/if}
    {:else if now.is === 'declined' && kind === 'pair'}
      <p class="lead">
        Nothing was paired. If the words were different, someone may be between the two devices: try again with a new
        code, on another network if you can.
      </p>
    {:else if now.is === 'declined'}
      <p class="lead">{kind === 'send' && session.peer ? `${visible(session.peer.name)} did not accept this, or did not answer in time.` : 'Nothing was saved or opened.'}</p>
    {:else}
      <p class="lead">You stopped it. The other device was told.</p>
    {/if}
  </div>
  <div class="buttons">
    {#if now.is === 'failed' && now.error.code === 'no_direct_path'}
      <button class="main" onclick={() => desk.go('network')}>Check this network</button>
      <button onclick={() => desk.go('settings')}>Settings</button>
    {:else if now.is === 'failed' && kind === 'send' && session.peer}
      <button class="main" onclick={sendAgain}>Try again</button>
    {:else if now.is === 'failed' && (kind === 'open' || kind === 'receive')}
      <button class="main" onclick={() => { desk.leave(session); desk.enterCode() }}>Enter a code</button>
    {:else if kind === 'pair'}
      <button class="main" onclick={() => { desk.leave(session); desk.go('pair') }}>Start again</button>
    {/if}
    <button onclick={() => desk.leave(session)}>Close</button>
  </div>
{/if}

<style>
  .steps { display: flex; flex-wrap: wrap; gap: 0.25rem 1.25rem; color: var(--text-3); font-size: 0.8125rem; }
  .steps [aria-current] { color: var(--text); font-weight: 700; text-decoration: underline; text-underline-offset: 0.35em; }
</style>
