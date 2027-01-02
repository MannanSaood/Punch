<script lang="ts">
  // For a code that several people use: a name, and what to send.
  import { chooseFiles, chooseWholeFolder, joinGroup, unpick } from '../../shared/api.ts'
  import type { Session } from '../../shared/types.ts'
  import { useDesk } from '../desk.svelte.ts'
  import FileRow from '../FileRow.svelte'
  import Icon from '../Icon.svelte'
  import { who } from '../words.ts'

  let { session }: { session: Session } = $props()
  const desk = useDesk()
  const { punch } = desk
  const sends = $derived(session.kind === 'send')
  let name = $state('')
  const ready = $derived(name.trim() !== '' && (!sends || punch.picked.length > 0))

  async function pick(folder = false) {
    const chosen = await desk.run(folder ? chooseWholeFolder : chooseFiles)
    if (chosen?.length) punch.picked.push(...chosen)
  }
  async function remove(id: string) {
    await desk.run(() => unpick(id))
    punch.picked = punch.picked.filter((it) => it.id !== id)
    await desk.settle()
  }
  async function join(event: SubmitEvent) {
    event.preventDefault()
    if (!ready) return
    const ids = sends ? punch.picked.map((it) => it.id) : []
    await desk.run(async () => {
      await joinGroup(session.id, name, ids)
      punch.picked = punch.picked.filter((it) => !ids.includes(it.id))
    })
    // The button that had the focus may be off now.
    await desk.settle()
  }
</script>

<form class="stack" onsubmit={join}>
  <p class="lead">{who(session)} {sends ? 'collects files' : 'has files for you'}. Your name tells them who you are.</p>
  <input class="input" bind:value={name} placeholder="Your name" aria-label="Your name" maxlength="40" autocomplete="off" spellcheck="false" />
  {#if sends}
    {#if punch.picked.length}
      <ul class="rows" aria-label="Files to send">
        {#each punch.picked as it (it.id)}<FileRow file={it.file} remove={() => remove(it.id)} />{/each}
      </ul>
    {/if}
    <div class="buttons">
      <button type="button" onclick={() => pick()}><Icon name="plus" />{punch.picked.length ? 'Add files' : 'Choose files'}</button>
      <button type="button" onclick={() => pick(true)}><Icon name="folder" />A whole folder</button>
    </div>
  {/if}
  <div class="buttons">
    <button class="main large" disabled={!ready}>{sends ? 'Send' : 'Ask for the files'}</button>
    <button type="button" class="large" onclick={() => desk.stop(session)}>Cancel</button>
  </div>
</form>

<style>
  .input { width: 100%; max-width: 24rem; font-size: 1.125rem; }
</style>
