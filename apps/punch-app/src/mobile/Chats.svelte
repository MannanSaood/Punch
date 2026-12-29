<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { punch, start } from './app.svelte.ts'
  import { Looks } from './look.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const chat = (to: Target) => start(() => api.chat(to), 'list')
</script>

<Step title={say.chat.title}>
  <div class="scroll">
    <p class="t2" style="margin-bottom:8px">{say.chat.text}</p>
    {#each punch.devices as it (it.id)}
      <Row
        icon={it.platform === 'android' ? 'phone' : 'devices'} title={visible(it.name)}
        note={!looks.online ? say.devices.looking : looks.online.includes(it.id) ? say.devices.reachable : say.devices.away}
        onclick={() => chat({ with: 'device', id: it.id })} />
    {/each}
  </div>
  {#snippet foot()}
    <button class="btn p" onclick={() => chat({ with: 'code' })}>{punch.devices.length ? say.chat.someoneElse : say.ports.code}</button>
  {/snippet}
</Step>
