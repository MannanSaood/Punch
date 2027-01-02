<script lang="ts">
  // One thing that runs or ran, whatever it is.
  import { copy, openPort, relayOnce, retry, savePort, settings, showSaved } from '../../shared/api.ts'
  import { size, visible } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import Qr from '../../shared/Qr.svelte'
  import Back from '../Back.svelte'
  import BigCode from '../BigCode.svelte'
  import CodeBox from '../CodeBox.svelte'
  import Conversation from '../Conversation.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import FileRow from '../FileRow.svelte'
  import Icon from '../Icon.svelte'
  import More from '../More.svelte'
  import Name from '../Name.svelte'
  import NameField from '../NameField.svelte'
  import Path from '../Path.svelte'
  import Progress from '../Progress.svelte'
  import Join from './Join.svelte'
  import { checking, files, portName, protocols, sentence, title, trouble, who } from '../words.ts'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  const { kind, state: now } = $derived(session)
  const other = $derived(who(session))
  const total = $derived(session.files.reduce((sum, it) => sum + it.size, 0))
  const folders = $derived(session.files.every((it) => it.folder))
  const risky = $derived(session.files.some((it) => it.risk === 'high' || it.disguised))

  const headline = $derived.by(() => {
    switch (now.is) {
      case 'preparing': return kind === 'send' ? checking(session.files) : 'Starting'
      case 'code':
        return kind === 'pair' ? 'Enter this code on the other device' : 'Give them this code'
      case 'calling': return `Looking for ${other}`
      case 'joining': return session.group ? 'Joining' : kind === 'send' ? 'Send files' : 'Get files'
      case 'asking': return `Waiting for ${other}`
      case 'question': return 'Punch asks you'
      case 'lost': return 'The connection was lost'
      case 'done':
        return { send: 'Sent', receive: 'Saved', pair: 'Paired', send_clipboard: 'Sent', receive_clipboard: 'Ready to paste' }[kind as string] ?? 'It ended'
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
  async function relay() {
    const id = await desk.run(() => relayOnce(session.id))
    if (!id) return
    desk.leave(session)
    desk.go('session', id)
  }

  // A port that is opened often gets a name.
  let name = $state('')
  let kept = $state('')
  const find = async () => {
    const all = (await desk.run(settings))?.saved_ports ?? []
    kept = all.find((it) => it.device === session.peer?.id && it.port === session.port?.port)?.name ?? ''
  }
  $effect(() => {
    if (kind === 'use_port' && session.peer) void find()
  })
  async function keep(event: Event) {
    event.preventDefault()
    if (!name.trim()) return
    await desk.run(() => savePort(session.id, name))
    await find()
    if (kept) desk.tell(`Saved as ${visible(kept)}.`)
  }
</script>

{#snippet heading()}
  {#if session.group}<Back to="several" id={session.group} label={session.peer ? 'all devices' : 'everybody'} />{/if}
  {#if kind === 'pair' && now.is !== 'done'}
    <ol class="steps">
      {#each ['Enter the code', 'Compare the words', 'Choose permissions'] as step, index (step)}
        {const here = $derived(now.is === 'question' || now.is === 'asking' ? 1 : 0)}
        <li aria-current={index === here ? 'step' : undefined}>{index + 1}. {step}</li>
      {/each}
    </ol>
  {/if}

  <h1 id="title" tabindex="-1" class={{ long: (session.files[0]?.name.length ?? 0) > 60 }}>
    {#if (now.is === 'calling' || now.is === 'asking') && session.peer}{now.is === 'calling' ? 'Looking' : 'Waiting'} for <Name text={session.peer.name} />
    {:else if (now.is === 'trying' || now.is === 'running') && session.files.length === 1}{kind === 'send' ? 'Sending' : 'Receiving'}
      <Name text={session.files[0]!.name} file={!session.files[0]!.folder} />
    {:else if (now.is === 'trying' || now.is === 'running') && session.port}{kind === 'share_port' ? 'Sharing port' : 'Port'} <span class="name">{portName(session.port)}</span>
    {:else}{headline}{/if}
  </h1>
{/snippet}

{#snippet fingerprints()}
  {#if session.files.some((it) => it.fingerprint)}
    <h3>Fingerprints</h3>
    {#each session.files as file, index (index)}
      <p class="note">{#if session.files.length > 1}<Name text={file.name} file={!file.folder} /><br />{/if}<span class="machine">{file.fingerprint}</span></p>
    {/each}
    <p class="note">The other side sees the same ones, if nothing changed on the way.</p>
  {/if}
{/snippet}

{#snippet traffic()}{#if session.traffic}{size(session.traffic)} went through it.{/if}{/snippet}

{#if now.is === 'code' || now.is === 'lost'}
  {@render heading()}
  <BigCode code={now.code} />
  <div class="spread fill">
    <div class="scan"><Qr code={now.code} /></div>
    <div class="stack">
      {#if now.is === 'lost'}
        <p class="lead">
          {#if session.progress}{size(session.progress.done)} of {size(session.progress.total)} arrived and is kept.{/if}
          The code still works. Try again on the other device.
        </p>
      {:else}
        <p class="lead">
          {#if kind === 'pair'}Type or scan it on the other device, under Devices, Pair a device.{:else}Type it on the other device, under Receive{kind === 'share_port' ? ' or Ports' : kind === 'chat' ? ' or Chat' : ''}, or scan it with Punch on a phone.{/if} It works once.
        </p>
      {/if}
      <CodeBox {session} code={now.code} />
      {#if now.is === 'code'}
        {#if kind === 'share_port' && session.port}
          <p class="lead">It opens port <b class="machine">{portName(session.port)}</b> for one other device.</p>
        {/if}
        {#if kind === 'send' || kind === 'share_port'}
          <More>
            {#if kind === 'send'}<ul class="rows">{#each session.files as file, index (index)}<FileRow {file} />{/each}</ul>{/if}
            {@render fingerprints()}
            <h3>With the punch command</h3>
            <p class="machine">punch {kind === 'send' ? 'receive' : 'forward'} {now.code}</p>
          </More>
        {/if}
      {/if}
    </div>
  </div>
{:else if kind === 'chat' && (now.is === 'trying' || now.is === 'running')}
  {@render heading()}
  <Conversation {session} />
{:else}
  <div class="spread fill">
    <!-- One drawing from the first knock to the last drop. -->
    {#if now.is === 'preparing'}<div class="scene"><Shape turns={['cookie', 'pill', 'clover', 'gem', 'sun', 'triangle']} size={16} /></div>
    {:else}<Path {session} />{/if}
    <div class="stack">
      {@render heading()}
      {#if now.is === 'preparing'}
        <p class="lead">
          {kind === 'send'
            ? 'Punch reads every file once, so that the other side can check that nothing changed.'
            : 'This takes a moment.'}
        </p>
        <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
      {:else if now.is === 'calling'}
        <p class="lead">{session.peer ? 'It has to be on, with Punch open.' : 'Checking the code with the other device.'}</p>
        <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
      {:else if now.is === 'joining' && !session.group}<Join {session} />
      {:else if now.is === 'joining'}
        <p class="lead">They still type their name.</p>
        <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
      {:else if now.is === 'asking'}
        <p class="lead">
          {#if kind === 'pair'}Someone has to confirm the words there too. Nothing is paired before that.
          {:else}Someone there has to approve {kind === 'send' ? files(session.files) : 'this'} first.{/if}
        </p>
        {#if session.words.length && !session.group}
          <p class="note">If they want to be sure that it is you, tell them these words:</p>
          <p class="words">{session.words.join(' ')}</p>
        {/if}
        <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
      {:else if now.is === 'question'}
        <p class="lead">
          {kind === 'pair'
            ? 'Compare the words in the window that opened, face to face or on a call.'
            : 'Answer in the window that opened. Nothing happens before that.'}
        </p>
        <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
      {:else if now.is === 'trying' || now.is === 'running'}
        {#if kind === 'send' || kind === 'receive'}
          {#if now.is === 'running'}<Progress {session} />{/if}
          <div><button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button></div>
        {:else if kind === 'share_port' && session.port}
          <p class="lead">
            {session.peer ? visible(session.peer.name) : 'The other device'} can use port {session.port.port}
            ({protocols[session.port.protocol]}) and nothing else. {session.streams ? `${session.streams} open now.` : 'Not used now.'}
            {@render traffic()}
          </p>
          <div><button class="main" onclick={() => desk.stop(session)}><Icon name="stop" />Stop sharing</button></div>
        {:else if kind === 'use_port' && session.port}
          {const address = $derived(`localhost:${session.port.local_port}`)}
          {#if session.port.local_port}
            <p class="lead">Programs on this computer can use it at <b class="machine">{address}</b>. {@render traffic()}</p>
            <div class="buttons">
              {#if session.port.protocol !== 'udp'}<button class="main" onclick={() => desk.run(() => openPort(session.id))}>Open in browser</button>{/if}
              <button onclick={() => desk.run(async () => { await copy(address); desk.tell('Address copied.') })}>Copy address</button>
              <button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button>
            </div>
            {#if session.peer && kept}<p class="note">Saved as <b class="name">{visible(kept)}</b>, under Ports.</p>
            {:else if session.peer}
              <More title="Open it often?">
                <form class="buttons" onsubmit={keep}>
                  <label for="keep">Name</label>
                  <input class="input" id="keep" bind:value={name} maxlength="64" autocomplete="off" placeholder="Jellyfin" />
                  <button>Save</button>
                </form>
                <p class="note">Then one click opens it. {visible(session.peer.name)} still decides each time.</p>
              </More>
            {/if}
          {:else}
            <div><button onclick={() => desk.stop(session)}>Cancel</button></div>
          {/if}
        {:else}
          <div><button onclick={() => desk.stop(session)}><Icon name="stop" />Stop</button></div>
        {/if}
      {:else if now.is === 'done'}
        {#if kind === 'send'}
          <p class="lead"><b class="name">{files(session.files)}</b> arrived{session.peer ? ` on ${visible(session.peer.name)}` : ''} unchanged.</p>
          {#if session.files.some((it) => it.fingerprint)}<More>{@render fingerprints()}</More>{/if}
          <div class="buttons">
            <button class="main large" onclick={() => desk.leave(session)}>Done</button>
            <button onclick={() => desk.pick(session.peer?.id ?? '')}>Send more</button>
          </div>
        {:else if kind === 'receive'}
          <p class="lead">
            {#if session.unasked && session.peer}
              Nobody was asked, because you allowed that for
              <button class="link" onclick={() => desk.go('device', session.peer!.id)}>{visible(session.peer.name)}</button>.
            {:else}Everything you accepted arrived unchanged.{/if}
          </p>
          <ul class="rows">
            {#each session.saved as name, index (index)}
              <li class="row"><Icon name={folders ? 'folder' : 'file'} /><div class="grow"><Name text={name} file={!folders} /></div>
                <button aria-label="Show {visible(name)} in its folder" onclick={() => desk.run(() => showSaved(session.id, index))}>Show in folder</button></li>
            {/each}
          </ul>
          {#if risky}<p><b class="warn">High risk.</b> Open it only if you trust the sender.</p>{/if}
          {#if session.files.some((it) => it.fingerprint)}<More>{@render fingerprints()}</More>{/if}
          <div><button class="main large" onclick={() => desk.leave(session)}>Done</button></div>
        {:else if kind === 'send_clipboard' || kind === 'receive_clipboard'}
          <p class="lead">
            {kind === 'send_clipboard' ? `Your text is on the clipboard of ${other}.` : 'The text is on your clipboard.'} Punch keeps no copy.
          </p>
          <div><button class="main large" onclick={() => desk.leave(session)}>Done</button></div>
        {:else if kind === 'pair' && session.peer}
          <p class="lead">
            <b class="name">{visible(session.peer.name)}</b> is paired. No more codes between these two. It may only do here what you
            allow.
          </p>
          <NameField id={session.peer.id} name={session.peer.name} />
          <div><button class="main" onclick={() => { const id = session.peer!.id; desk.leave(session); desk.go('device', id) }}>See this device</button></div>
        {:else}
          <p class="lead">The other device left. {@render traffic()}</p>
          <div><button class="main large" onclick={() => desk.leave(session)}>Done</button></div>
        {/if}
      {:else}
        <div class="stack">
          {#if now.is === 'failed'}
            <p class="lead">{sentence(now.error.message)}</p>
            {#if session.saved.length}<p>These files arrived and are kept: <span class="name">{session.saved.map(visible).join(', ')}</span></p>{/if}
            {#if session.unasked}<p>Nobody was asked, because you allowed that.</p>{/if}
          {:else if now.is === 'declined' && kind === 'pair'}
            <p class="lead">
              Nothing was paired. If the words were different, someone may be between the two devices: try again with a new
              code, on another network if you can.
            </p>
          {:else if now.is === 'declined'}
            <p class="lead">{kind === 'send' && session.peer ? `${visible(session.peer.name)} did not accept this, or did not answer in time.` : 'Nothing was saved or opened.'}</p>
          {:else}
            <p class="lead">You stopped it. The other device was told. {@render traffic()}</p>
          {/if}
        </div>
        <div class="buttons">
          {#if now.is === 'failed' && now.error.code === 'no_direct_path'}
            <button class="main" onclick={() => desk.go('network')}>Check this network</button>
            {#if session.can_relay}<button onclick={relay}>Use the relay once</button>{/if}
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
    </div>
  </div>
{/if}

<style>
  /* As large as the window allows, so that a phone reads it from the chair. */
  .scan { justify-self: center; width: min(18rem, 100%, 52vh); min-width: min(9rem, 100%); }
  .words { font: 600 1.25rem/1.4 var(--sans); }
  .steps { display: flex; flex-wrap: wrap; gap: 0.25rem; color: var(--text-2); font-size: 0.8125rem; }
  .steps li { padding: 0.375rem 0.875rem; border-radius: 1rem; background: var(--card); }
  .steps [aria-current] { color: var(--bg); background: var(--text); font-weight: 600; }
</style>
