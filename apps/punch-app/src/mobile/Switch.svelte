<script lang="ts">
  import { feel } from '../shared/alive/feel.ts'
  import Icon, { type IconName } from './Icon.svelte'

  // It shows what is true, and not what was tapped: some changes ask first.
  type Props = { on: boolean; title: string; note?: string; icon?: IconName; label?: string; busy?: boolean; felt?: boolean; change: (on: boolean) => void }
  let { on, title, note, icon, label = title, busy = false, felt = true, change }: Props = $props()
  // svelte-ignore state_referenced_locally
  let shown = on
  $effect(() => {
    if (on === shown) return
    shown = on
    if (felt) feel('animations', on ? 'press' : 'release')
  })
</script>

<div class="item">
  {#if icon}<span class="ic"><Icon name={icon} size={20} /></span>{/if}
  <div class="g"><p class="b">{title}</p>{#if note}<p class="n t2">{note}</p>{/if}</div>
  <button class="sw" role="switch" aria-checked={on} aria-label={label} disabled={busy} onclick={() => change(!on)}><span class="k"></span></button>
</div>
