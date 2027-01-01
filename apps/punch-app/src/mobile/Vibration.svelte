<script lang="ts">
  // What of the app can be felt. Turning something on lets one feel it at once.
  import * as api from '../shared/api.ts'
  import { feel } from '../shared/alive/feel.ts'
  import type { HapticPart, Haptics } from '../shared/types.ts'
  import { run } from './app.svelte.ts'
  import Step from './Step.svelte'
  import Switch from './Switch.svelte'
  import { say } from './text.ts'

  let now = $state<Haptics>()
  let busy = $state(false)
  const load = async () => void (now = (await api.settings()).haptics)
  $effect(() => void run(load))

  const parts: HapticPart[] = ['animations', 'touchpad', 'scrolling', 'remote']
  const change = (part: HapticPart, on: boolean) =>
    run(async () => {
      busy = true
      try {
        await api.changeSettings({ haptics: { ...now!, [part]: on } })
        if (on) feel(part, part === 'scrolling' ? 'tick' : 'press')
      } finally {
        await load()
        busy = false
      }
    })
</script>

<Step title={say.vibration.title}>
  <div class="scroll">
    {#if now}
      <div class="stack">
        <div>
          {#each parts as part (part)}
            <Switch {busy} felt={false} title={say.vibration[part]} note={say.vibration[`${part}Note`]} on={now[part]} change={(on) => change(part, on)} />
          {/each}
        </div>
        <p class="n t2">{say.vibration.note}</p>
      </div>
    {/if}
  </div>
</Step>
