<script lang="ts">
  import { untrack } from 'svelte'
  import * as api from '../shared/api.ts'
  import { deviceName, punch, run } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { what, id }: { what: 'name' | 'device' | 'server' | 'relay'; id: string } = $props()
  let text = $state<string>()
  let problem = $state('')
  let same = $state(false)
  let busy = $state(false)
  const notes = { name: say.settings.nameNote, device: say.device.nameNote, server: say.settings.serverNote, relay: say.settings.relayNote }

  const title = $derived(what === 'device' ? say.device.name : say.settings[what])
  const isName = $derived(what === 'name' || what === 'device')

  $effect(() => void run(async () => {
    text = what === 'device' ? untrack(() => deviceName(id)) : what === 'name' ? (await api.thisDevice()).name : (await api.settings())[what]
  }))

  async function save() {
    problem = ''
    same = false
    busy = true
    try {
      if (what === 'name') await api.setName(text ?? '')
      else if (what === 'device') {
        await api.renameDevice(id, text ?? '')
        await punch.loadDevices()
      } else if (!(await api.changeSettings({ [what]: text ?? '' }))) {
        same = true
        return
      }
      nav.back()
    } catch (it) {
      problem = api.problem(it).message
    } finally {
      busy = false
    }
  }
</script>

<Step {title}>
  <form class="scroll" id="edit" onsubmit={(event) => { event.preventDefault(); void save() }}>
    {#if text !== undefined}
      <div class="stack">
        <input class="field" bind:value={text} aria-label={title} aria-describedby="about" autocomplete="off" autocapitalize={isName ? 'sentences' : 'none'} spellcheck="false" enterkeyhint="done" />
        <p class="t2" id="about">{notes[what]}</p>
        {#if problem}<Problem title={problem} />{/if}
        {#if same}<p role="status">{say.settings.unchanged}</p>{/if}
      </div>
    {/if}
  </form>
  {#snippet foot()}<button class="btn p" form="edit" disabled={busy}>{say.save}</button>{/snippet}
</Step>
