<script lang="ts">
  import * as api from '../shared/api.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { active, punch, start, subject, who } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import HaveCode from './HaveCode.svelte'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const open = $derived(active().filter((it) => it.kind === 'chat'))
  const others = $derived(punch.devices.filter((it) => !open.some((one) => one.peer?.id === it.id)))
  const chat = (to: Target) => start(() => api.chat(to), 'list')
</script>

<Step title={say.chat.title}>
  <div class="scroll">
    <div class="stack">
      <HaveCode what="chat" />
      {#if open.length}
        <section>
          <h2 class="lab">{say.home.running}</h2>
          {#each open as it (it.id)}
            <Row icon="chat" title={it.state.is === 'code' ? subject(it) : who(it)} note={it.state.is === 'code' ? say.code.waiting : say.chat.back} onclick={() => nav.go({ at: 'session', id: it.id })} />
          {/each}
        </section>
      {/if}
      {#if others.length}
        <section>
          <h2 class="lab">{say.chat.with}</h2>
          {#each others as it (it.id)}
            <Row device={it} near={looks.near(it.id)} title={visible(it.name)} note={looks.reach(it.id)} onclick={() => chat({ with: 'device', id: it.id })} />
          {/each}
        </section>
      {:else if !open.length}
        <div class="picture"><Shape is="pill" look="soft" size={7} alive><Icon name="chat" size={40} weight={1.2} /></Shape></div>
      {/if}
      <p class="n t2 mid-text">{say.chat.private}</p>
    </div>
  </div>
  {#snippet foot()}
    <button class="btn p" onclick={() => chat({ with: 'code' })}>{punch.devices.length ? say.send.someoneElse : say.send.code}</button>
  {/snippet}
</Step>
