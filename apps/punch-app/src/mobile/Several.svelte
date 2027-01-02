<script lang="ts">
  // The same files for several devices. Each one fills up with what it got, and
  // a tap shows more about it.
  import * as api from '../shared/api.ts'
  import { formOf } from '../shared/alive/body.ts'
  import Fill from '../shared/alive/Fill.svelte'
  import { isOver, level, size } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { punch, run, stop, stopping, subject, together, who, words } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { group }: { group: string } = $props()
  const all = $derived(together(group))
  const running = $derived(all.filter((it) => !isOver(it)))
  const sent = $derived(all.filter((it) => it.state.is === 'done').length)
  const total = $derived(all[0]?.files.reduce((sum, it) => sum + it.size, 0) ?? 0)
  const isPhone = (it: Session) => ['android', 'ios'].includes(punch.devices.find((one) => one.id === it.peer?.id)?.platform ?? '')

  function status(it: Session) {
    const { state } = it
    if (stopping.has(it.id) && !isOver(it)) return say.stopping
    if (state.is === 'running') return `${level(it)}%`
    if (state.is === 'failed') return words(state.error)[0]
    return say.several.is[state.is] ?? say.wait.trying
  }

  const finish = () =>
    run(async () => {
      const ids = all.map((it) => it.id)
      nav.home()
      await Promise.all(ids.map(api.dismiss))
    })
</script>

<Step title={running.length ? say.several.sending(all.length) : say.several.sent(sent, all.length)} back={() => nav.home()}>
  <div class="scroll">
    <div class="stack">
      <p class="mid-text t2">{all[0] ? subject(all[0]) : ''}, {size(total)}</p>
      <div class="grid">
        {#each all as it (it.id)}
          <button onclick={() => nav.go({ at: 'session', id: it.id })}>
            <Fill is={formOf(it.peer?.name ?? '')} value={level(it)} size={7} off={isOver(it) && it.state.is !== 'done'}>
              <Icon name={it.state.is === 'done' ? 'ok' : isPhone(it) ? 'phone' : 'devices'} size={30} />
            </Fill>
            <span class="name">{who(it)}</span>
            <span class="n t2">{status(it)}</span>
          </button>
        {/each}
      </div>
    </div>
  </div>
  {#snippet foot()}
    {#if running.length}<button class="btn" onclick={() => running.forEach((it) => stop(it.id))}>{say.several.stop}</button>
    {:else}<button class="btn p" onclick={finish}>{say.finished}</button>{/if}
  {/snippet}
</Step>

<style>
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(140px, 100%), 1fr)); gap: 28px 12px; padding-top: 8px; }
  :global(main) .grid button { display: grid; justify-items: center; align-content: start; gap: 4px; min-width: 0; text-align: center; }
  .grid :global(.fill) { margin-bottom: 8px; }
  .grid span { max-width: 100%; overflow-wrap: anywhere; }
  .grid .name { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  :global(.big) .grid { grid-template-columns: 1fr; }
</style>
