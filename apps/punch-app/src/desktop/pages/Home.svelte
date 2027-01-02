<script lang="ts">
  import { collect, showSaved } from '../../shared/api.ts'
  import { seen } from '../../shared/alive/guide.svelte.ts'
  import CodeField from '../CodeField.svelte'
  import Cog from '../Cog.svelte'
  import { useDesk, type Page } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import type { IconName } from '../icons.ts'
  import Two from '../Two.svelte'
  import { isOver } from '../../shared/format.ts'
  import { files } from '../words.ts'

  const desk = useDesk()
  $effect(() => {
    void desk.over
    void desk.loadPast()
  })
  let letters = $state(0)
  const gather = () => desk.run(async () => desk.go('several', await collect()))
  const known = seen()
  const first = $derived(!known && desk.past?.length === 0 && !desk.punch.devices.length)
  // Files that nobody was asked about are shown even if the rest never came.
  const all = $derived(
    desk.punch.sessions.filter((it) => it.kind === 'receive' && it.saved.length && (it.state.is === 'done' || (it.unasked && isOver(it)))).toReversed(),
  )
  const arrived = $derived(all.slice(0, 2))
  const unasked = $derived(all.slice(2).filter((it) => it.unasked).length)
  const more: [Page, string, IconName][] = $derived([
    ['chat', 'Chat', 'chat'], ['terminal', 'Terminal', 'terminal'], ['ports', 'Ports', 'port'],
    ...(first ? [['guide', 'See how it works', 'play'] as [Page, string, IconName]] : []),
  ])
</script>

<h1 class="sr" id="title" tabindex="-1">Home</h1>
<Two act={() => desk.pick('')} busy={!!desk.active.length} open={desk.punch.dragging} {letters}>
  {#snippet first()}
    <Icon name="up" />
    <span class="word">Send</span>
    {#if desk.punch.dragging}<span class="hint">Nothing is sent yet</span>{/if}
  {/snippet}
  {#snippet second()}
    <Icon name="down" />
    <h2 class="word get">Receive</h2>
    <CodeField bind:letters />
  {/snippet}
  {#snippet below()}
    <div class="more">
      {#each more as [page, text, icon], index (page)}
        <button onclick={() => desk.go(page)}><Cog way={index % 2 ? -1 : 1}><Icon name={icon} /></Cog>{text}</button>
      {/each}
      <button onclick={gather}><Cog way={more.length % 2 ? -1 : 1}><Icon name="receive" /></Cog>Collect files</button>
    </div>
  {/snippet}
</Two>

<svelte:window onfocus={() => desk.loadDesktop()} />
{#if desk.punch.picked.length || arrived.length || desk.desktop?.newer}
  <ul class="pills">
    {#if desk.punch.picked.length}
      <li>
        <Icon name="file" />
        <span class="grow"><span class="name" dir="ltr">{files(desk.punch.picked.map((it) => it.file))}</span></span>
        <button onclick={() => desk.go('send')}>Choose who gets this</button>
      </li>
    {/if}
    {#each arrived as it (it.id)}
      <li>
        <Icon name="receive" />
        <span class="grow"><button class="link" onclick={() => desk.go('session', it.id)}>{files(it.files)}</button><span class="note">{it.unasked ? 'Nobody was asked' : 'Just arrived'}</span></span>
        <button onclick={() => desk.run(() => showSaved(it.id, 0))}>Show in folder</button>
      </li>
    {/each}
    {#if unasked}
      <li>
        <Icon name="receive" />
        <span class="grow">{unasked} more came without a question</span>
        <button onclick={() => desk.go('history')}>History</button>
      </li>
    {/if}
    {#if desk.desktop?.newer}
      <li>
        <Icon name="down" />
        <span class="grow">Punch {desk.desktop.newer} is there</span>
        <button onclick={() => desk.update()}>Look at it</button>
      </li>
    {/if}
  </ul>
{/if}

<style>
  .hint { font-weight: 600; }
  .get { --word: 2.15em; }
  .more { flex: none; display: flex; flex-wrap: wrap; justify-content: center; gap: 0.5rem clamp(0.5rem, 4cqi, 2.5rem); }
  .more button { display: grid; justify-items: center; align-content: start; gap: 0.5rem; padding: 0.375rem 0.75rem; min-width: 6.25rem; background: none; border-radius: 1.5rem; font: 600 0.875rem/1.3 var(--sans); color: var(--text-2); }
  .more button:hover { color: var(--text); }
</style>
