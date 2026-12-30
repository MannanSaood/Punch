<script lang="ts">
  import { untrack } from 'svelte'
  import { size } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'

  let { session }: { session: Session } = $props()
  const progress = $derived(session.progress)
  const percent = $derived(progress?.total ? Math.floor((progress.done / progress.total) * 100) : 0)
  let speed = $state(0)
  let last: { time: number; done: number } | undefined

  // Bytes a second, evened out, so that the time left does not jump around.
  $effect(() => {
    const done = progress?.done
    if (done === undefined) return
    const time = performance.now()
    if (last && time - last.time < 500) return
    if (last && done > last.done) {
      const now = ((done - last.done) / (time - last.time)) * 1000
      untrack(() => (speed = speed ? speed * 0.7 + now * 0.3 : now))
    }
    last = { time, done }
  })

  function left(seconds: number) {
    if (seconds < 60) return `about ${Math.max(1, Math.ceil(seconds))} s left`
    if (seconds < 3600) return `about ${Math.ceil(seconds / 60)} min left`
    return `about ${Math.floor(seconds / 3600)} h ${Math.ceil((seconds % 3600) / 60)} min left`
  }
</script>

<div class="stack tight">
  <progress aria-label="Progress" max="100" value={percent}></progress>
  {#if progress}
    <p>{percent}%, {size(progress.done)} of {size(progress.total)}
      {#if speed && progress.done < progress.total}
        <span class="note">{size(speed)} a second, {left((progress.total - progress.done) / speed)}</span>
      {/if}
    </p>
  {/if}
</div>
