<script lang="ts">
  import { say } from './text.ts'

  // It shows what is true, and not what was tapped: some changes ask first.
  type Props = { on: boolean; title: string; note?: string; busy?: boolean; change: (on: boolean) => void }
  let { on, title, note, busy = false, change }: Props = $props()
</script>

<div class="item">
  <div class="g"><p>{title}</p>{#if note}<p class="n t2">{note}</p>{/if}</div>
  <button class="sw" role="switch" aria-checked={on} aria-label={title} disabled={busy} onclick={() => change(!on)}>
    <span class="n">{on ? say.on : say.off}</span><span class="k"></span>
  </button>
</div>
