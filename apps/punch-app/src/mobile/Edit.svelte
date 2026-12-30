<script lang="ts">
  import * as api from '../shared/api.ts'
  import { run } from './app.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { what }: { what: 'name' | 'server' | 'relay' } = $props()
  let text = $state<string>()
  let problem = $state('')
  let same = $state(false)
  let busy = $state(false)
  const notes = { name: say.settings.nameNote, server: say.settings.serverNote, relay: say.settings.relayNote }

  $effect(() => void run(async () => {
    text = what === 'name' ? (await api.thisDevice()).name : (await api.settings())[what]
  }))

  async function save() {
    problem = ''
    same = false
    busy = true
    try {
      if (what === 'name') await api.setName(text ?? '')
      else if (!(await api.changeSettings({ [what]: text ?? '' }))) {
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

<Step title={say.settings[what]}>
  <form class="scroll" id="edit" onsubmit={(event) => { event.preventDefault(); void save() }}>
    {#if text !== undefined}
      <div class="stack">
        <input class="field" bind:value={text} aria-label={say.settings[what]} aria-describedby="about" autocomplete="off" autocapitalize={what === 'name' ? 'sentences' : 'none'} spellcheck="false" enterkeyhint="done" />
        <p class="t2" id="about">{notes[what]}</p>
        {#if problem}<Problem title={problem} />{/if}
        {#if same}<p role="status">{say.settings.unchanged}</p>{/if}
      </div>
    {/if}
  </form>
  {#snippet foot()}<button class="btn p" form="edit" disabled={busy}>{say.save}</button>{/snippet}
</Step>
