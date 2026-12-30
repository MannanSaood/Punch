<script lang="ts">
  // One session, in whatever state it is. Questions about it are never here:
  // they are dialogs of the system, which no script can answer.
  import * as api from '../shared/api.ts'
  import { isOver, size, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { finish, mind, punch, run, start, stopAndLeave, subject, ui, who, words } from './app.svelte.ts'
  import Connection from './Connection.svelte'
  import Icon from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import { Rate } from './rate.svelte.ts'
  import Step from './Step.svelte'
  import Talk from './Talk.svelte'
  import { say } from './text.ts'
  import Wait from './Wait.svelte'

  let { session }: { session: Session } = $props()

  let copied = $state(false)
  let place = $state('')
  let onlyDirect = $state(false)
  $effect(() => {
    void run(async () => {
      const settings = await api.settings()
      place = settings.saved_in
      onlyDirect = settings.direct_only
    })
  })

  const phase = $derived(session.state)
  const code = $derived(session.state.is === 'code' || session.state.is === 'lost' ? session.state.code : '')
  const progress = $derived(session.progress)
  const name = $derived(who(session))
  const files = $derived(session.kind === 'send' || session.kind === 'receive')
  const receives = $derived(session.kind === 'receive')
  const total = $derived(session.files.reduce((sum, it) => sum + it.size, 0))
  const risky = $derived(session.files.some((it) => it.risk === 'high' || it.disguised))

  const rate = new Rate()
  $effect(() => {
    if (session.progress) rate.add(session.progress)
  })
  const percent = $derived(
    session.progress?.total ? Math.floor((session.progress.done / session.progress.total) * 100) : 0,
  )

  const waiting = $derived.by((): [string, string] | undefined => {
    switch (phase.is) {
      case 'preparing':
        return session.kind === 'send' ? [say.wait.files, say.wait.filesNote] : [say.wait.starting, say.wait.startingNote]
      case 'calling':
        return session.kind === 'open'
          ? [say.receive.checking, say.receive.checkingNote]
          : [say.wait.calling(name), say.wait.callingNote]
      case 'asking':
        return session.kind === 'pair' ? [say.wait.pairing, say.wait.pairingNote] : [say.wait.asking, say.wait.askingNote(name)]
      case 'question':
        return [say.wait.question, say.wait.questionNote]
      case 'trying':
        return [say.wait.trying, say.wait.tryingNote]
      default:
        return undefined
    }
  })

  const codeFor = $derived.by(() => {
    const [first] = session.files
    if (session.kind === 'send' && first) return say.code.files(visible(first.name), session.files.length - 1)
    if (session.kind === 'share_port') return say.code.port(subject(session))
    return session.kind === 'chat' ? say.code.chat : say.code.pair
  })
  /** Read one by one, and not as a number. */
  const spelled = $derived(code.replaceAll('-', ',').split('').join(' '))

  const over = $derived.by((): { title: string; what: [string, string] } | undefined => {
    if (!isOver(session) || phase.is === 'done') return undefined
    const title =
      session.kind === 'send' ? say.transfer.notSent
      : session.kind === 'receive' ? say.transfer.notReceived
      : session.kind === 'pair' ? say.pair.failed
      : session.kind === 'share_port' || session.kind === 'use_port' ? say.ports.closed
      : subject(session)
    if (phase.is === 'failed') return { title, what: words(phase.error) }
    if (phase.is === 'stopped') return { title, what: [say.transfer.stopped, files ? say.transfer.stoppedNote : ''] }
    if (session.kind === 'pair') return { title, what: [say.pair.declined, ''] }
    if (receives) return { title, what: [say.transfer.declinedHere, say.transfer.declinedHereNote] }
    return { title, what: [say.transfer.declinedThere, session.kind === 'send' ? say.transfer.declinedNote : ''] }
  })
  // Punch keeps the files only for this case.
  const again = $derived(session.kind === 'send' && phase.is === 'failed' && session.peer !== null)
  const lost = $derived(phase.is === 'failed' && phase.error.code === 'lost' && !session.peer && ui.code !== '')

  const copy = () =>
    run(async () => {
      await api.copy(code)
      copied = true
    })
</script>

{#snippet fingerprints()}
  {#if session.files.some((it) => it.fingerprint)}
    <div>
      <p class="n t2">{say.code.fingerprint}</p>
      {#each session.files as it}
        {#if session.files.length > 1}<p class="n name">{visible(it.name)}</p>{/if}
        <p class="fp">{it.fingerprint}</p>
      {/each}
      <p class="n t2">{say.code.fingerprintNote}</p>
    </div>
  {/if}
{/snippet}

{#if session.kind === 'chat' && (phase.is === 'running' || (isOver(session) && punch.messages[session.id]?.length))}
  <Talk {session} />
{:else if waiting}
  <Step title={waiting[0]}>
    <Wait title={waiting[0]} text={waiting[1]}>
      {#if phase.is === 'trying'}<p class="t2">{onlyDirect ? say.wait.tryingOnly : say.wait.tryingRelay}</p>{/if}
      {#if session.kind === 'send' && phase.is === 'preparing'}<p class="name">{subject(session)}</p>{/if}
    </Wait>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.cancel}</button>{/snippet}
  </Step>
{:else if phase.is === 'code'}
  <Step title={say.code.title} two>
    <div class="scroll">
      <div class="stack">
        <p class="b" style="overflow-wrap:anywhere">{codeFor}{files ? `, ${size(total)}` : ''}</p>
        <p class="code"><span class="sr">{spelled}</span><span aria-hidden="true">{code}</span></p>
        <p>{session.kind === 'pair' ? say.code.howPair : say.code.how}</p>
        <p class="t2">{say.code.once}</p>
        {@render fingerprints()}
        <p class="row" role="status"><span class="dot"></span><span>{say.code.waiting}</span></p>
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={copy}><Icon name="copy" size={20} />{copied ? say.code.copied : say.code.copy}</button>
      <button class="btn p" onclick={() => run(() => api.shareCode(session.id))}><Icon name="share" size={20} />{say.code.share}</button>
      <button class="btn full" onclick={() => stopAndLeave(session.id)}>{say.code.cancel}</button>
    {/snippet}
  </Step>
{:else if phase.is === 'lost'}
  <Step title={say.lost.title}>
    <div class="scroll">
      <div class="stack">
        <div class="bar"><i style:width={`${percent}%`}></i></div>
        <Problem title={progress ? say.lost.saved(size(progress.done), size(progress.total)) : say.lost.title} text={say.lost.note} />
        <p class="code"><span class="sr">{spelled}</span><span aria-hidden="true">{code}</span></p>
        <p class="name">{subject(session)}</p>
        <p class="row" role="status"><span class="dot"></span><span>{say.code.waiting}</span></p>
      </div>
    </div>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.lost.discard}</button>{/snippet}
  </Step>
{:else if phase.is === 'running' && files}
  <Step title={receives ? say.transfer.receiving : say.transfer.sending}>
    <div class="scroll">
      <div class="stack">
        <p class="pct" aria-hidden="true">{percent}%</p>
        <div class="bar" role="progressbar" aria-label={subject(session)} aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}><i style:width={`${percent}%`}></i></div>
        <div>
          <p class="name">{subject(session)}</p>
          {#if progress}
            <p class="t2">{say.transfer.done(size(progress.done), size(progress.total))}{rate.now ? `, ${say.transfer.rate(size(rate.now))}` : ''}</p>
            {#if rate.left(progress)}<p class="t2">{say.transfer.seconds(rate.left(progress))}</p>{/if}
          {/if}
        </div>
        <Connection {session} />
        <p class="t2">{receives ? say.transfer.from(name) : say.transfer.to(name)}</p>
        <p class="n t2">{say.transfer.leave}</p>
      </div>
    </div>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.transfer.cancel}</button>{/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'share_port'}
  <Step title={say.ports.shared}>
    <div class="scroll">
      <div class="stack">
        <p class="name large">{subject(session)}</p>
        <p>{session.peer ? say.ports.openTo(name) : say.ports.openToCode}</p>
        <Connection {session} />
        <p class="t2">{say.ports.connections(session.streams)}</p>
      </div>
    </div>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'use_port'}
  <Step title={say.ports.open} two>
    <div class="scroll">
      <div class="stack">
        {#if session.port?.local_port}<p class="name large chosen">localhost:{session.port.local_port}</p>{/if}
        <p class="name">{subject(session)}</p>
        <p>{say.ports.on(name)}</p>
        <Connection {session} />
        <p>{say.ports.openNote}</p>
        <p class="t2">{say.ports.connections(session.streams)}</p>
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>
      <button class="btn p" onclick={() => run(() => api.openPort(session.id))}>{say.ports.browser}</button>
    {/snippet}
  </Step>
{:else if phase.is === 'running'}
  <Step title={subject(session)}>
    <Wait title={subject(session)} text={say.wait.startingNote} />
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'done' && files}
  <Step title={receives ? say.transfer.received : say.transfer.sent} two={receives}>
    <div class="scroll">
      <div class="center stack">
        <Icon name="ok" size={72} weight={1} />
        <div>
          <p class="name large">{subject(session)}</p>
          <p class="t2">{size(total)}{session.connection ? `, ${session.connection === 'direct' ? say.history.direct : say.history.relay}` : ''}</p>
        </div>
        {#if receives}
          <p>{say.transfer.savedIn(place)}</p>
          {#each session.saved as it}
            {#if !session.files.some((file) => file.name === it)}<p class="n t2" style="overflow-wrap:anywhere">{say.transfer.kept(visible(it))}</p>{/if}
          {/each}
        {/if}
        {@render fingerprints()}
        {#if receives && risky}<p class="note warn"><b class="w">{say.transfer.careful}</b> {say.transfer.carefulNote}</p>{/if}
      </div>
    </div>
    {#snippet foot()}
      {#if receives}<button class="btn" onclick={() => run(() => api.showSaved(session.id, 0))}>{say.transfer.show}</button>{/if}
      <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
    {/snippet}
  </Step>
{:else if phase.is === 'done' && session.kind === 'pair'}
  <Step title={say.pair.done} two>
    <div class="scroll">
      <div class="center stack">
        <Icon name="ok" size={72} weight={1} />
        <p class="name large">{name}</p>
        <p>{say.pair.doneNote(name)}</p>
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={() => session.peer && nav.replace({ at: 'device', id: session.peer.id })}>{say.pair.open}</button>
      <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
    {/snippet}
  </Step>
{:else}
  <Step title={over?.title ?? (session.kind === 'chat' ? say.chat.title : say.ports.closed)} two={again || lost}>
    <div class="scroll">
      <div class="stack">
        {#if over}<Problem title={over.what[0]} text={over.what[1]} />{:else}<p>{session.kind === 'chat' ? say.chat.ended : say.ports.closedNote}</p>{/if}
        {#if files || session.port}<p class="name">{subject(session)}</p>{/if}
      </div>
    </div>
    {#snippet foot()}
      {#if again}<button class="btn" onclick={() => run(() => mind(total, () => start(() => api.retry(session.id))))}>{say.tryAgain}</button>{/if}
      {#if lost}<button class="btn" onclick={() => { ui.again = ui.code; nav.replace({ at: 'receive' }) }}>{say.tryAgain}</button>{/if}
      <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
    {/snippet}
  </Step>
{/if}
