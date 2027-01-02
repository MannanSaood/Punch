<script lang="ts">
  // One code for several people, and everybody who came with it.
  import * as api from '../shared/api.ts'
  import { isOver, size, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { run, stop, stopAndLeave, stopping, subject, together, words } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import More from './More.svelte'
  import { nav } from './nav.svelte.ts'
  import People from './People.svelte'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'
  import Ticket from './Ticket.svelte'
  import Wait from './Wait.svelte'

  let { host }: { host: Session } = $props()
  const all = $derived(together(host.id))
  const running = $derived(all.filter((it) => !isOver(it)))
  const done = $derived(all.filter((it) => it.state.is === 'done').length)
  const collects = $derived(host.kind === 'collect')
  const code = $derived(host.state.is === 'code' && !stopping.has(host.id) ? host.state.code : '')
  const wrong = $derived(host.state.is === 'failed' ? words(host.state.error) : undefined)
  const files = $derived(
    host.files.length ? `${host.files.length === 1 ? visible(host.files[0]!.name) : say.transfer.files(host.files.length)}, ${size(host.files.reduce((sum, it) => sum + it.size, 0))}` : '',
  )
  const title = $derived(
    code ? subject(host)
    : running.length ? say.group.now(running.length)
    : all.length ? (collects ? say.group.got : say.group.sent)(done, all.length)
    : say.group.closed,
  )

  let copied = $state(false)
  const copy = () =>
    run(async () => {
      await api.copy(code)
      copied = true
    })
  const finish = () =>
    run(async () => {
      const ids = [host, ...all].map((it) => it.id)
      nav.home()
      await Promise.all(ids.map(api.dismiss))
    })
</script>

{#if host.state.is === 'preparing'}
  <Step title={subject(host)}>
    <Wait title={collects ? say.wait.starting : say.wait.files} text={collects ? say.wait.startingNote : say.wait.filesNote} />
    {#snippet foot()}<button class="btn" onclick={() => stopAndLeave(host.id)}>{say.cancel}</button>{/snippet}
  </Step>
{:else}
  <Step {title} two={!!code} back={() => nav.home()}>
    <div class="scroll">
      <div class="stack">
        {#if code}
          <div>
            <Ticket {code} />
            <p class="mid-text" style="margin-top:12px">{say.group.how}</p>
          </div>
        {/if}
        {#if wrong}<Problem title={wrong[0]} text={wrong[1]} />{/if}
        {#if all.length}<People {all} />
        {:else if !wrong}<p class="t2 mid-text" role="status">{code ? say.group.nobody : say.group.closedNote}</p>{/if}
        {#if code}<More title={files || say.group.about}><p>{say.group.limits}</p></More>{/if}
      </div>
    </div>
    {#snippet foot()}
      {#if code}
        <button class="btn" onclick={copy}><Icon name={copied ? 'ok' : 'copy'} size={20} />{copied ? say.code.copied : say.code.copy}</button>
        <button class="btn p" onclick={() => run(() => api.shareCode(host.id))}><Icon name="share" size={20} />{say.code.share}</button>
        <button class="btn quiet full" onclick={() => stop(host.id)}>{say.group.close}</button>
      {:else if running.length}<button class="btn" onclick={() => running.forEach((it) => stop(it.id))}>{say.several.stop}</button>
      {:else}<button class="btn p" onclick={finish}>{say.finished}</button>{/if}
    {/snippet}
  </Step>
{/if}
