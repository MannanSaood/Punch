<script lang="ts">
  import { chooseWholeFolder, handOut, send, sendToAll, unpick } from '../../shared/api.ts'
  import { size } from '../../shared/format.ts'
  import Back from '../Back.svelte'
  import Cog from '../Cog.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import FileRow from '../FileRow.svelte'
  import Icon from '../Icon.svelte'
  import Recipients from '../Recipients.svelte'

  const desk = useDesk()
  const { punch } = desk
  /** Those that are still paired. */
  const devices = $derived(desk.to.filter((id) => desk.device(id)))
  const total = $derived(punch.picked.reduce((sum, it) => sum + it.file.size, 0))
  // More files make it larger, up to a point.
  const large = $derived(Math.min(15 + punch.picked.length, 19))

  async function remove(id: string) {
    await desk.run(() => unpick(id))
    punch.picked = punch.picked.filter((it) => it.id !== id)
    await desk.settle()
  }

  async function cancel() {
    await Promise.all(punch.picked.map((it) => unpick(it.id).catch(() => {})))
    punch.picked = []
    desk.go('home')
  }

  async function sending(work: (ids: string[]) => Promise<string>) {
    const ids = punch.picked.map((it) => it.id)
    const started = await work(ids)
    punch.picked = punch.picked.filter((it) => !ids.includes(it.id))
    return started
  }

  function start() {
    const [id] = devices
    if (devices.length < 2) return void desk.begin(() => sending((ids) => send(ids, id ? { with: 'device', id } : { with: 'code' })))
    void desk.run(async () => desk.go('several', await sending((ids) => sendToAll(ids, $state.snapshot(devices)))))
  }
  const share = () => void desk.run(async () => desk.go('several', await sending(handOut)))
</script>

<Back to="home" label="Home" title="Send files" />
<div class="spread fill">
  <div class="stack">
    <button class="load" aria-label="Add files" title="Add files" onclick={() => desk.pick()}>
      <Cog size={large} look={punch.picked.length ? 'light' : 'dark'}>
        {#if punch.picked.length}<span class="total">{size(total)}</span>{/if}
        <Icon name="plus" />
      </Cog>
    </button>
    <button class="quiet" onclick={() => desk.pick(undefined, chooseWholeFolder)}><Icon name="folder" />A whole folder</button>
    {#if punch.picked.length}
      <ul class="rows" aria-label="Files to send">
        {#each punch.picked as it (it.id)}<FileRow file={it.file} remove={() => remove(it.id)} />{/each}
      </ul>
    {/if}
  </div>
  <div class="stack">
    <Recipients label="Who gets them?" bind:to={desk.to} several />
    <div class="buttons">
      <button class="main large" disabled={!punch.picked.length} onclick={start}>{devices.length > 1 ? `Send to ${devices.length}` : devices.length ? 'Send' : 'Make a code'}</button>
      {#if !devices.length}<button class="large" disabled={!punch.picked.length} onclick={share}>For several people</button>{/if}
      <button class="large" onclick={cancel}>Cancel</button>
    </div>
  </div>
</div>

<style>
  .load { justify-self: center; padding: 0; background: none; border-radius: 50%; font: 400 1rem/1.4 var(--sans); }
  .load:hover { background: none; }
  .load :global(.disc) { gap: 0.75rem; }
  .load :global(.icon) { width: 2rem; height: 2rem; }
  .quiet { justify-self: center; background: none; color: var(--text-2); }
  .quiet:hover { color: var(--text); }
  .total { font: 800 min(2.25rem, 9vw)/1.1 var(--display); }
</style>
