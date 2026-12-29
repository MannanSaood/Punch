<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { punch, start } from './app.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let typed = $state('8080')
  const port = $derived(/^\d{1,5}$/.test(typed) ? Number(typed) : 0)
  const good = $derived(port >= 1 && port <= 65535)
  // Others may not use ports of this phone at all until that is turned on.
  const allowed = $derived(punch.devices.filter((it) => it.permissions.includes('ports')))
  const share = (to: Target) => start(() => api.sharePort({ port, protocol: 'tcp', to }))
</script>

<Step title={say.ports.shareTitle}>
  <div class="scroll">
    <div class="stack">
      <p id="which">{say.ports.which}</p>
      <input class="field" inputmode="numeric" maxlength="5" autocomplete="off" bind:value={typed} aria-label={say.ports.field} aria-invalid={!good} />
      {#if !good}<p role="alert">{say.ports.range}</p>{/if}
      <p class="t2">{say.ports.codeNote}</p>
      {#if good && allowed.length}
        <section>
          <h2 class="lab">{say.ports.who}</h2>
          {#each allowed as it (it.id)}
            <Row icon={it.platform === 'android' ? 'phone' : 'devices'} title={visible(it.name)} onclick={() => share({ with: 'device', id: it.id })} />
          {/each}
        </section>
      {/if}
    </div>
  </div>
  {#snippet foot()}
    <button class="btn p" disabled={!good} onclick={() => share({ with: 'code' })}>{allowed.length ? say.ports.someoneElse : say.ports.code}</button>
  {/snippet}
</Step>
