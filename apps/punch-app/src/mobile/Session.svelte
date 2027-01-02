<script lang="ts">
  // One session, in whatever state it is. Questions about it are never here:
  // they are dialogs of the system, which no script can answer.
  import * as api from '../shared/api.ts'
  import Drops from '../shared/alive/Drops.svelte'
  import Tick from '../shared/alive/Tick.svelte'
  import Wall from '../shared/alive/Wall.svelte'
  import Wave from '../shared/alive/Wave.svelte'
  import { isOver, size, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { drawing, finish, here, mind, punch, relayed, run, start, stopAndLeave, stopping, subject, ui, who, words } from './app.svelte.ts'
  import Connection from './Connection.svelte'
  import { edges } from './edges.svelte.ts'
  import Icon from './Icon.svelte'
  import Kept from './Kept.svelte'
  import More from './More.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Row from './Row.svelte'
  import Join from './Join.svelte'
  import { Rate } from './rate.svelte.ts'
  import StayReachable from './StayReachable.svelte'
  import Step from './Step.svelte'
  import Talk from './Talk.svelte'
  import { say } from './text.ts'
  import Ticket from './Ticket.svelte'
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
  const text = $derived(session.kind === 'send_clipboard' || session.kind === 'receive_clipboard')
  const total = $derived(session.files.reduce((sum, it) => sum + it.size, 0))
  const risky = $derived(session.files.some((it) => it.risk === 'high' || it.disguised))

  const rate = new Rate()
  $effect(() => {
    if (session.progress) rate.add(session.progress)
  })
  const percent = $derived(
    session.progress?.total ? Math.floor((session.progress.done / session.progress.total) * 100) : 0,
  )

  const arrived = $derived(files && phase.is === 'done')
  /** A small file is there before anybody sees it leave. */
  const justNow = $derived(arrived && !!session.ended && Date.now() - Date.parse(session.ended) < 2500)

  const waiting = $derived.by((): [string, string] | undefined => {
    switch (phase.is) {
      case 'preparing':
        return session.kind === 'send' ? [session.files.some((it) => it.folder) ? say.wait.folder : say.wait.files, say.wait.filesNote] : [say.wait.starting, say.wait.startingNote]
      case 'calling':
        if (session.kind === 'tv') return [say.tv.starting, say.tv.startingNote]
        return session.kind === 'open'
          ? [say.receive.checking, say.receive.checkingNote]
          : [say.wait.calling(name), say.wait.callingNote]
      case 'joining':
        return [say.group.joining, say.group.joiningNote]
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

  const over = $derived.by((): { title: string; what: [string, string] } | undefined => {
    if (!isOver(session) || phase.is === 'done') return undefined
    const title =
      session.kind === 'send' || session.kind === 'send_clipboard' ? say.transfer.notSent
      : receives && session.saved.length ? say.transfer.notAll
      : receives || session.kind === 'receive_clipboard' ? say.transfer.notReceived
      : session.kind === 'pair' ? say.pair.failed
      : session.kind === 'share_port' || session.kind === 'use_port' ? say.ports.closed
      : subject(session)
    if (phase.is === 'failed' && session.kind === 'tv' && phase.error.code === 'not_reachable') return { title, what: say.tv.notStarted }
    if (phase.is === 'failed' && session.kind === 'tv' && phase.error.code === 'lost') return { title, what: say.tv.lost }
    if (phase.is === 'failed') return { title, what: words(phase.error) }
    if (phase.is === 'stopped') return { title, what: [say.transfer.stopped, files ? say.transfer.stoppedNote : ''] }
    if (session.kind === 'pair') return { title, what: [say.pair.declined, ''] }
    if (session.kind === 'tv') return { title, what: [say.transfer.declinedHere, ''] }
    if (receives || session.kind === 'receive_clipboard') return { title, what: [say.transfer.declinedHere, say.transfer.declinedHereNote] }
    return { title, what: [say.transfer.declinedThere, files || text ? say.transfer.declinedNote : ''] }
  })
  // Punch keeps the files only for this case.
  const again = $derived(session.kind === 'send' && phase.is === 'failed' && session.peer !== null)
  const lost = $derived(phase.is === 'failed' && phase.error.code === 'lost' && !session.peer && ui.code !== '')

  // The question for it is a dialog of the system.
  const relay = () =>
    run(() =>
      mind(session.kind === 'send' ? total : 0, () =>
        void run(async () => {
          const id = await api.relayOnce(session.id)
          if (!id) return
          relayed.add(id)
          nav.replace({ at: 'session', id })
        }),
      ),
    )

  const copy = () =>
    run(async () => {
      await api.copy(code)
      copied = true
    })
</script>

{#snippet fingerprints()}
  {#if session.files.some((it) => it.fingerprint)}
    <p class="b">{session.files.length === 1 && session.files[0]?.folder ? say.code.folderFingerprint : say.code.fingerprint}</p>
    {#each session.files as it}
      <div>
        {#if session.files.length > 1}<p class="name">{visible(it.name)}</p>{/if}
        <p class="fp">{it.fingerprint}</p>
      </div>
    {/each}
    <p>{say.code.fingerprintNote}</p>
  {/if}
{/snippet}

{#if stopping.has(session.id) && !isOver(session)}
  <Step title={say.stopping}>
    <Wait title={say.stopping} text={say.wait.startingNote}><p class="name">{subject(session)}</p></Wait>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if session.kind === 'chat' && (phase.is === 'running' || (isOver(session) && punch.messages[session.id]?.length))}
  <Talk {session} />
{:else if phase.is === 'joining' && !session.group}
  <Join {session} />
{:else if waiting}
  <Step title={waiting[0]}>
    <Wait title={waiting[0]} text={waiting[1]} scene={phase.is === 'preparing' ? undefined : drawing(session)}>
      {#if phase.is === 'trying'}<p class="n t3">{onlyDirect && !relayed.has(session.id) ? say.wait.tryingOnly : say.wait.tryingRelay}</p>{/if}
      {#if phase.is === 'asking' && session.words.length && !session.group}
        <p class="n t2">{say.join.words}</p>
        <p class="b large">{session.words.join(' ')}</p>
      {/if}
      {#if session.kind === 'send' && phase.is === 'preparing'}<p class="name">{subject(session)}</p>{/if}
    </Wait>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.cancel}</button>{/snippet}
  </Step>
{:else if phase.is === 'code'}
  <Step title={say.code.title} two>
    <div class="scroll">
      <div class="stack">
        <div>
          <Ticket {code} />
          <p class="mid-text" style="margin-top:12px">{session.kind === 'pair' ? say.code.howPair : session.kind === 'share_port' ? say.code.howPort : session.kind === 'chat' ? say.code.howChat : say.code.how}</p>
        </div>
        <div>
          <Wall {...drawing(session)} />
          <p class="n t2 mid-text" role="status" style="margin-top:6px">{say.code.waiting}</p>
        </div>
        <More title={`${codeFor}${files ? `, ${size(total)}` : ''}`}>
          <p>{say.code.once}</p>
          {@render fingerprints()}
        </More>
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={copy}><Icon name={copied ? 'ok' : 'copy'} size={20} />{copied ? say.code.copied : say.code.copy}</button>
      <button class="btn p" onclick={() => run(() => api.shareCode(session.id))}><Icon name="share" size={20} />{say.code.share}</button>
      <button class="btn quiet full" onclick={() => stopAndLeave(session.id)}>{say.code.cancel}</button>
    {/snippet}
  </Step>
{:else if phase.is === 'lost'}
  <Step title={say.lost.title}>
    <div class="scroll">
      <div class="stack">
        <div>
          <Ticket {code} />
          <p class="mid-text" style="margin-top:12px">{say.lost.note}</p>
        </div>
        <div>
          <Wave value={percent} label={subject(session)} moves={false} />
          <p class="n t2" style="margin-top:8px">{progress ? say.lost.saved(size(progress.done), size(progress.total)) : subject(session)}</p>
        </div>
        <div>
          <Wall {...drawing(session)} />
          <p class="n t2 mid-text" role="status" style="margin-top:6px">{say.code.waiting}</p>
        </div>
      </div>
    </div>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.lost.discard}</button>{/snippet}
  </Step>
{:else if files && (phase.is === 'running' || phase.is === 'done')}
  <!-- One screen, so that the last drops still arrive when it is over. -->
  <Step title={receives ? (arrived ? say.transfer.received : say.transfer.receiving) : arrived ? say.transfer.sent : say.transfer.sending} two={receives && arrived}>
    <div class="scroll">
      <div class="stack way">
        <Drops value={arrived ? 100 : percent} label={subject(session)} way={receives ? 'in' : 'out'} over={arrived} from={justNow ? 0 : undefined} hole={edges.hole} />
        <div class="about">
          {#if !arrived}<p class="pct" aria-hidden="true">{percent}<small>%</small></p>{/if}
          <p class="name large">{subject(session)}</p>
          {#if arrived && receives && risky}<p class="w b">{say.transfer.careful}</p>{/if}
          {#if arrived}<p class="t2">{size(total)}</p>
          {:else if progress}
            <!-- Always two lines, or everything above would jump. -->
            <p class="n t2 even">{say.transfer.done(size(progress.done), size(progress.total))}<br />{[rate.now ? say.transfer.rate(size(rate.now)) : '', rate.left(progress) ? say.transfer.seconds(rate.left(progress)) : ''].filter(Boolean).join(', ') || '\u00a0'}</p>
          {/if}
          {#if session.connection}
            <p class="tag" role="status"><span class={['dot', { on: session.connection === 'direct' }]}></span>{say.transfer.how(session.connection === 'direct' ? say.connection.direct : say.connection.relay, name, receives)}</p>
          {/if}
          {#if !arrived && session.connection === 'relay'}
            <p class="n t2">{say.connection.relayNote}</p>
            <button class="btn s" onclick={() => nav.go({ at: 'network' })}>{say.connection.check}</button>
          {/if}
          {#if arrived && receives}
            <p class="n t2">{say.transfer.savedIn(session.guest && session.group ? `${place}/${visible(session.saved[0] ?? '')}` : place)}</p>
            {#if session.unasked}<p class="n t2">{say.transfer.unasked(name)}</p>{/if}
          {/if}
          {#if arrived && session.files.some((it) => it.fingerprint)}
            <div class="details">
              <More title={say.details}>
                {#each session.saved as it}
                  {#if !session.files.some((file) => file.name === it)}<p style="overflow-wrap:anywhere">{say.transfer.kept(visible(it))}</p>{/if}
                {/each}
                {@render fingerprints()}
              </More>
            </div>
          {/if}
        </div>
      </div>
    </div>
    {#snippet foot()}
      {#if arrived}
        {#if receives}<button class="btn" onclick={() => run(() => api.showSaved(session.id, 0))}>{say.transfer.show}</button>{/if}
        <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
      {:else}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.transfer.cancel}</button>{/if}
    {/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'share_port'}
  <Step title={say.ports.shared}>
    <div class="scroll">
      <div class="stack">
        <Connection {session} />
        <div class="panel">
          <p class="name large">{subject(session)}</p>
          <p class="n t2">{say.ports.connections(session.streams)}</p>
          {#if session.traffic}<p class="n t2">{say.ports.passed(size(session.traffic))}</p>{/if}
        </div>
      </div>
    </div>
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'use_port'}
  <Step title={say.ports.open} two={session.port?.protocol !== 'udp'}>
    <div class="scroll">
      <div class="stack">
        <Connection {session} />
        <div class="panel">
          <p class="name">{subject(session)}</p>
          {#if session.port?.local_port}<p class="machine chosen">localhost:{session.port.local_port}</p>{/if}
          <p class="n t2">{say.ports.connections(session.streams)}</p>
          {#if session.traffic}<p class="n t2">{say.ports.passed(size(session.traffic))}</p>{/if}
        </div>
        {#if session.peer && session.port?.local_port}<Kept {session} />{/if}
        <More title={say.ports.who}><p>{say.ports.openNote}</p></More>
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>
      {#if session.port?.protocol !== 'udp'}
        <button class="btn p" onclick={() => run(() => api.openPort(session.id))}>{say.ports.browser}</button>
      {/if}
    {/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'hosted_phone'}
  <Step title={subject(session)}>
    <div class="scroll">
      <div class="stack">
        <Wall {...drawing(session)} />
        <p class="large">{say.screen.seen(name)}</p>
        <p class="t2">{say.screen.note}{session.touches ? ` ${session.types ? say.screen.used : say.screen.touched}` : ''}</p>
        {#if !session.touches}<Row icon="pointer" title={say.screen.touch} note={say.screen.touchNote} onclick={() => run(api.openFingers)} />{/if}
      </div>
    </div>
    {#snippet foot()}<button class="btn p" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'running' && session.kind === 'tv'}
  <Step title={subject(session)}>
    <div class="scroll">
      <div class="stack">
        <Wall {...drawing(session)} />
        <p class="large">{say.tv.shown(name)}</p>
        <p class="t2">{say.tv.note}</p>
      </div>
    </div>
    {#snippet foot()}<button class="btn p" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'running'}
  <Step title={subject(session)}>
    <Wait title={subject(session)} text={say.wait.startingNote} scene={text ? drawing(session) : undefined} />
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(session.id)}>{say.stop}</button>{/snippet}
  </Step>
{:else if phase.is === 'done' && text}
  <Step title={session.kind === 'send_clipboard' ? say.pasted.sent : say.pasted.received}>
    <div class="scroll">
      <div class="center stack">
        <Tick size={7} />
        <p class="large">{session.kind === 'send_clipboard' ? say.pasted.sentNote(name) : say.pasted.receivedNote}</p>
        <p class="t2">{say.pasted.kept}</p>
      </div>
    </div>
    {#snippet foot()}<button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>{/snippet}
  </Step>
{:else if phase.is === 'done' && session.kind === 'pair'}
  <Step title={say.pair.done} two>
    <div class="scroll">
      <div class="center stack">
        <Tick size={7} />
        <p class="name large">{name}</p>
        <p class="t2">{say.pair.doneNote}</p>
        {#if session.peer}<button class="btn quiet" onclick={() => session.peer && nav.go({ at: 'edit', what: 'device', id: session.peer.id })}><Icon name="edit" />{say.pair.name}</button>{/if}
        <StayReachable offer />
      </div>
    </div>
    {#snippet foot()}
      <button class="btn" onclick={() => session.peer && nav.replace({ at: 'device', id: session.peer.id })}>{say.pair.open}</button>
      <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
    {/snippet}
  </Step>
{:else}
  <Step title={over?.title ?? (session.kind === 'chat' ? say.chat.title : session.kind === 'tv' ? say.tv.over : say.ports.closed)} two={again || lost}>
    <div class="scroll">
      <div class="stack">
        <Wall {...drawing(session)} />
        {#if over}<Problem title={over.what[0]} text={over.what[1]} />{:else}<p>{session.kind === 'chat' ? say.chat.ended : session.kind === 'tv' ? say.tv.overNote : say.ports.closedNote}</p>{/if}
        {#if files || session.port}<p class="name">{subject(session)}</p>{/if}
        {#if receives && session.saved.length}
          <p style="overflow-wrap:anywhere">{say.transfer.partly(place, session.saved.map((it) => visible(it)).join(', '))}</p>
          {#if session.unasked}<p class="n t2">{say.transfer.unasked(name)}</p>{/if}
        {/if}
        {#if session.kind === 'use_port' && session.peer && session.port?.local_port}<Kept {session} />{/if}
        {#if session.can_relay && session.kind !== 'terminal' && session.kind !== 'pointer'}
          <button class="btn s" onclick={relay}>{say.relay.once}</button>
          <p class="n t2">{say.relay.note}</p>
        {/if}
      </div>
    </div>
    {#snippet foot()}
      {#if again}<button class="btn" onclick={() => run(() => mind(total, () => start(() => api.retry(session.id))))}>{say.tryAgain}</button>{/if}
      {#if lost}<button class="btn" onclick={() => { ui.again = ui.code; nav.replace({ at: 'receive' }) }}>{say.tryAgain}</button>{/if}
      <button class="btn p" onclick={() => finish(session.id)}>{say.finished}</button>
    {/snippet}
  </Step>
{/if}

<style>
  .way { display: flex; flex-direction: column; align-items: center; justify-content: center; min-height: 100%; gap: 28px; }
  .way > :global(*) { margin: 0; }
  .way { --wide: min(68cqw, 34dvh, 300px); }
  .about { width: 100%; display: grid; justify-items: center; gap: 10px; text-align: center; }
  .about .large { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .even { font-variant-numeric: tabular-nums; }
  .details { width: 100%; text-align: left; }
  .pct small { font: 600 .4em/1 var(--sans); color: var(--text-2); }
  /* Large text needs the room more. */
  :global(.big) .way { --wide: min(56cqw, 22dvh); gap: 20px; }
  @media (max-height: 480px) and (orientation: landscape) {
    .way { flex-direction: row; gap: 32px; --wide: 46dvh; }
    .way .about { width: auto; flex: 1; justify-items: start; text-align: left; }
  }
</style>
