<script lang="ts">
  // One code for several people, and everybody who came with it.
  import { dismiss } from '../../shared/api.ts'
  import { isOver, size } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import Qr from '../../shared/Qr.svelte'
  import Shape from '../../shared/alive/Shape.svelte'
  import Back from '../Back.svelte'
  import BigCode from '../BigCode.svelte'
  import CodeBox from '../CodeBox.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import People from '../People.svelte'
  import { checking, files, sentence, trouble } from '../words.ts'

  let { host }: { host: Session } = $props()
  const desk = useDesk()
  const all = $derived(desk.together(host.id))
  const running = $derived(all.filter((it) => !isOver(it)))
  const done = $derived(all.filter((it) => it.state.is === 'done').length)
  const collects = $derived(host.kind === 'collect')
  const people = (count: number) => (count === 1 ? '1 person' : `${count} people`)
  const headline = $derived.by(() => {
    if (!isOver(host)) return collects ? 'Collect files' : 'Send to several people'
    if (running.length) return `${people(running.length)} still here`
    if (all.length) return `${collects ? 'Files from' : 'Sent to'} ${done === all.length ? people(done) : `${done} of ${people(all.length)}`}`
    return host.state.is === 'failed' ? trouble(host.state.error) : 'The code is closed'
  })
  $effect(() => {
    desk.say(headline)
    void desk.settle()
  })

  function close() {
    for (const it of [host, ...all]) void dismiss(it.id).catch(() => {})
    desk.go('home')
  }
</script>

<Back to="home" label="Home" title={headline} />
{#if host.state.is === 'code'}
  <BigCode code={host.state.code} />
  <div class="spread fill">
    <div class="scan"><Qr code={host.state.code} /></div>
    <div class="stack">
      {#if all.length}<People {all} size={6} />
      {:else}
        <p class="lead">
          Everyone types it under Receive, or scans it with Punch on a phone. You say yes to each of them{collects ? '' : ' before they get anything'}.
          {#if !collects}They get <b class="name">{files(host.files)}</b>, {size(host.files.reduce((sum, it) => sum + it.size, 0))}.{/if}
        </p>
        <p class="note">It works for 10 minutes, and for 16 people at a time.</p>
      {/if}
      <CodeBox session={host} code={host.state.code} cancel="Close the code" />
    </div>
  </div>
{:else if !isOver(host)}
  <div class="spread fill">
    <div class="scene"><Shape turns={['cookie', 'pill', 'clover', 'gem', 'sun', 'triangle']} size={16} /></div>
    <div class="stack">
      <p class="lead">{host.files.length ? `${checking(host.files)}, so that everybody can check that nothing changed.` : 'This takes a moment.'}</p>
      <div><button onclick={() => desk.stop(host)}>Cancel</button></div>
    </div>
  </div>
{:else}
  {#if host.state.is === 'failed'}<p class="lead">{sentence(host.state.error.message)}</p>
  {:else if !all.length}<p class="lead">Nobody came.</p>{/if}
  {#if all.length}<People {all} />{/if}
  <div class="buttons">
    {#if running.length}<button class="large" onclick={() => running.forEach((it) => desk.stop(it))}><Icon name="stop" />Stop all</button>
    {:else}<button class="main large" onclick={close}>Done</button>{/if}
  </div>
{/if}

<style>
  .scan { justify-self: center; width: min(18rem, 100%, 52vh); min-width: min(9rem, 100%); }
</style>
