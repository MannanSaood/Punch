<script lang="ts">
  // The same files for several devices.
  import * as api from '../shared/api.ts'
  import { isOver, size } from '../shared/format.ts'
  import { run, stop, subject, together } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import People from './People.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { group }: { group: string } = $props()
  const all = $derived(together(group))
  const running = $derived(all.filter((it) => !isOver(it)))
  const sent = $derived(all.filter((it) => it.state.is === 'done').length)
  const total = $derived(all[0]?.files.reduce((sum, it) => sum + it.size, 0) ?? 0)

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
      <People {all} />
    </div>
  </div>
  {#snippet foot()}
    {#if running.length}<button class="btn" onclick={() => running.forEach((it) => stop(it.id))}>{say.several.stop}</button>
    {:else}<button class="btn p" onclick={finish}>{say.finished}</button>{/if}
  {/snippet}
</Step>
