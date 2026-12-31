<script lang="ts">
  // Types a code and waits for the answer of the other side. Whatever the code
  // is for, the session says so afterwards.
  import { onDestroy, type Snippet } from 'svelte'
  import * as api from '../shared/api.ts'
  import Wall from '../shared/alive/Wall.svelte'
  import type { Problem as Wrong } from '../shared/types.ts'
  import { find, here, stopping, ui, words } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import Problem from './Problem.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'
  import Wait from './Wait.svelte'

  type Props = { title: string; text: string; children?: Snippet }
  let { title, text, children }: Props = $props()

  // Empty, except to continue a lost transfer: a code that worked is used up.
  let typed = $state(ui.again)
  ui.again = ''
  ui.code = ''
  let session = $state('')
  let wrong = $state<[string, string]>()

  const shaped = (it: string) => {
    const all = it.toUpperCase().replace(/[^0-9A-Z]/g, '').slice(0, 10)
    return [all.slice(0, 4), all.slice(4, 7), all.slice(7)].filter(Boolean).join('-')
  }

  // Keyboards on phones lose letters if the text changes while they compose a
  // word, so the dashes come afterwards.
  function tidy(event: Event) {
    const field = event.currentTarget as HTMLInputElement
    if (event instanceof InputEvent && event.isComposing) return
    if (field.selectionStart === field.value.length) typed = shaped(field.value)
  }

  // The wall opens a little with every character.
  const letters = $derived(shaped(typed).replaceAll('-', '').length)

  async function open() {
    typed = shaped(typed)
    wrong = undefined
    try {
      session = await api.openCode(typed)
      if (left) cancel()
    } catch (it) {
      failed(api.problem(it))
    }
  }

  function failed(it: Wrong) {
    session = ''
    wrong = words(it)
  }

  async function paste() {
    wrong = undefined
    try {
      typed = shaped(await api.pasteCode())
    } catch {
      wrong = [say.receive.noPaste, say.receive.noPasteNote]
    }
  }

  // Goes on by itself, like a code that was typed. Every question comes after it.
  let scanning = $state(false)
  async function scan() {
    if (scanning) return
    scanning = true
    wrong = undefined
    try {
      const code = await api.scanCode()
      if (!code || left) return
      typed = shaped(code)
      await open()
    } catch {
      wrong = [say.receive.noScan, say.receive.noScanNote]
    } finally {
      scanning = false
    }
  }

  function cancel() {
    stopping.add(session)
    void api.stop(session).catch(() => {})
    session = ''
  }

  // Leaving ends the check, also with the back gesture. Going on to what the
  // code opened is not leaving. `session` cannot tell the two apart: while a
  // component goes away, Svelte gives the values from before.
  let left = false
  let opened = false
  onDestroy(() => {
    left = true
    if (session && !opened) cancel()
  })

  $effect(() => {
    const it = session && find(session)
    if (!it) return
    if (it.kind !== 'open') {
      ui.code = typed
      opened = true
      return nav.replace({ at: 'session', id: it.id })
    }
    if (it.state.is === 'failed') {
      failed(it.state.error)
      void api.dismiss(it.id).catch(() => {})
    }
  })
</script>

{#if session}
  <Step title={say.receive.checking} back={cancel}>
    <Wait title={say.receive.checking} text={say.receive.checkingNote} scene={{ how: 'look', mine: here.form, theirs: 'circle' }} />
    {#snippet foot()}<button class="btn" onclick={cancel}>{say.cancel}</button>{/snippet}
  </Step>
{:else}
  <Step {title} two>
    <form class="scroll" id="code" onsubmit={(event) => { event.preventDefault(); void open() }}>
      <div class="stack">
        <div class="way"><Wall mine={here.form} open={(letters / 10) * 0.9} push={letters} /></div>
        <p class="t2 mid-text">{text}</p>
        <input
          class="field typed" bind:value={typed} oninput={tidy} oncompositionend={tidy} onblur={() => (typed = shaped(typed))}
          placeholder="0000-XXX-XXX" aria-label={say.codeField} autocapitalize="characters" autocomplete="off" autocorrect="off"
          spellcheck="false" maxlength="14" enterkeyhint="go" />
        {#if wrong}<Problem title={wrong[0]} text={wrong[1]} />{/if}
        {@render children?.()}
      </div>
    </form>
    {#snippet foot()}
      <button class="btn" onclick={paste}>{say.paste}</button>
      <!-- One place for the next step: nobody types and scans. -->
      {#if letters}<button class="btn p" form="code" disabled={letters < 10}>{say.next}</button>
      {:else}<button class="btn p" onclick={scan}><Icon name="scan" size={20} />{say.scan}</button>{/if}
    {/snippet}
  </Step>
{/if}

<style>
  /* The keyboard takes half of the screen. The field comes first then. */
  @media (max-height: 520px) { .way { display: none; } }
</style>
