<script lang="ts">
  import type { MediaKey } from '../shared/types.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { say } from './text.ts'

  let { press }: { press: (key: MediaKey) => void } = $props()
  const keys: [MediaKey, IconName][] = [['quieter', 'quieter'], ['previous', 'previous'], ['play_pause', 'playPause'], ['next', 'next'], ['louder', 'louder']]
</script>

<div class="media" role="group" aria-label={say.media.title}>
  {#each keys as [key, icon] (key)}
    <button class={{ large: key === 'play_pause' }} aria-label={say.media[key]} onclick={() => press(key)}><Icon name={icon} /></button>
  {/each}
</div>

<style>
  .media { display: flex; gap: 6px; flex: none; }
  button { flex: 1 1 48px; min-width: 48px; min-height: 52px; display: grid; place-items: center; border-radius: 26px; background: var(--card); touch-action: manipulation; transition: flex-grow .5s var(--spring), border-radius .5s var(--spring), background .15s; }
  .large { flex-grow: 1.5; background: var(--raised); }
  button:active { flex-grow: 1.9; border-radius: 14px; background: var(--raised-2); transition-duration: .12s; }
</style>
