<script lang="ts">
  import { send, unpick } from '../../shared/api.ts'
  import { useDesk } from '../desk.svelte.ts'
  import FileRow from '../FileRow.svelte'
  import Icon from '../Icon.svelte'
  import Recipients from '../Recipients.svelte'

  const desk = useDesk()
  const { punch } = desk
  const device = $derived(desk.device(desk.to))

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

  function start() {
    const ids = punch.picked.map((it) => it.id)
    void desk.begin(async () => {
      const id = await send(ids, device ? { with: 'device', id: device.id } : { with: 'code' })
      punch.picked = punch.picked.filter((it) => !ids.includes(it.id))
      return id
    })
  }
</script>

<h1 id="title" tabindex="-1">Send files</h1>
<div class="stack tight">
  <ul class="rows" aria-label="Files to send">
    {#each punch.picked as it (it.id)}<FileRow file={it.file} remove={() => remove(it.id)} />{:else}<li class="row">No file chosen yet.</li>{/each}
  </ul>
  <div><button onclick={() => desk.pick()}><Icon name="plus" />Add files</button></div>
</div>
<Recipients label="Who gets them?" note="Makes a code that works once" bind:to={desk.to} />
<div class="buttons">
  <button class="main" disabled={!punch.picked.length} onclick={start}>{device ? 'Send' : 'Make a code'}</button>
  <button onclick={cancel}>Cancel</button>
</div>
