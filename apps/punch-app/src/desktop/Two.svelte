<script lang="ts">
  // The two sides of a connection. They turn each other, and lean over until they
  // fit well into the room that is there, without filling it.
  import { onMount, type Snippet } from 'svelte'
  import { waves } from '../shared/alive/body.ts'
  import { Gears, meshed } from '../shared/alive/gears.ts'

  type Props = {
    act: () => unknown
    off?: boolean
    /** Something runs, so they turn faster. */
    busy?: boolean
    /** Files are held over the window: the first one makes room for them. */
    open?: boolean
    /** Each character of a code turns them a little further. */
    letters?: number
    first: Snippet
    second: Snippet
    /** What belongs right under them. */
    below?: Snippet
  }
  let { act, off = false, busy = false, open = false, letters = 0, first, second, below }: Props = $props()

  const COUNT = 8
  const [ONE, TWO, FAR] = [138, 122, 264]
  let wide = $state(0)
  let high = $state(0)
  let under = $state(0)

  const box = (lean: number) => {
    const [x, y] = [FAR * Math.cos(lean), FAR * Math.sin(lean)]
    return { lean, x: ONE + x, y: ONE + y, width: Math.max(ONE + x + TWO, ONE * 2), height: Math.max(ONE + y + TWO, ONE * 2) }
  }
  const leans = Array.from({ length: 29 }, (_, index) => box(0.17 + (index * (Math.PI / 2 - 0.17)) / 28))
  const now = $derived.by(() => {
    if (!wide) return { ...leans[0]!, scale: 1, least: 0 }
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize)
    const fit = (it: ReturnType<typeof box>) => Math.min(wide / it.width, (high - under) / it.height)
    const best = leans.reduce((a, b) => (fit(b) > fit(a) ? b : a))
    // What is in them has to fit, so the page scrolls before they get too small.
    const least = (11.5 * rem) / ONE
    // A little more than that, or the two answers would take turns.
    if (fit(best) > least * 1.01) return { ...best, scale: Math.max(least, Math.min(fit(best) * 0.84, (16 * rem) / ONE)), least: 0 }
    const tall = leans.find((it) => it.width * least <= wide)
    return tall && { ...tall, scale: least, least: tall.height * least }
  })
  const lean = $derived(now?.lean ?? 0)

  const gears = new Gears([1, -1], (turn) => [turn, meshed(COUNT, lean, turn)])
  $effect(() => {
    void lean
    gears.rest = busy ? 0.4 : 0.06
    gears.wake()
  })
  $effect(() => {
    // Only where there is room for it.
    gears.grow(0, open && now && !now.least ? 1.09 : 1)
    gears.grow(1, open ? 0.84 : 1)
  })
  let before = 0
  $effect(() => {
    if (letters !== before) gears.kick(letters > before ? 1.5 : -1.5)
    before = letters
  })
  onMount(() => gears.start())

  function hold(event: PointerEvent, index: number) {
    if (off || (event.target as Element).closest('form')) return
    gears.hold(event, index)
  }
</script>

{#snippet shape(index: number, size: number)}
  <svg viewBox="-{size} -{size} {size * 2} {size * 2}" aria-hidden="true"><path bind:this={gears.lines[index]} d={waves(COUNT, size, 9)} /></svg>
{/snippet}

<div class={['room', { plain: !now }]} bind:clientWidth={wide} bind:clientHeight={high} style:min-height={now?.least ? `${now.least + under}px` : undefined}>
  <div class="group">
  <div class="two" style:width={now && `${now.width * now.scale}px`} style:height={now && `${now.height * now.scale}px`} style:--k={now?.scale}>
    <button class="one light" disabled={off} bind:this={gears.places[0]} onpointerdown={(it) => hold(it, 0)} onclick={() => gears.dragged || act()} style:--r={ONE} style:--x={ONE} style:--y={ONE}>
      {@render shape(0, ONE)}{@render first()}
    </button>
    <!-- Turning it is only for fun. What it does is in it. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="one dark" bind:this={gears.places[1]} onpointerdown={(it) => hold(it, 1)} style:--r={TWO} style:--x={now?.x} style:--y={now?.y}>
      {@render shape(1, TWO)}{@render second()}
    </div>
  </div>
  {#if below}<div class="under" bind:clientHeight={under}>{@render below()}</div>{/if}
  </div>
</div>

<style>
  .room { flex: 1 0 0; min-width: 0; position: relative; }
  .group { display: flex; flex-direction: column; align-items: center; justify-content: center; }
  .room:not(.plain) > .group { position: absolute; inset: 0; }
  .two { position: relative; flex: none; }
  .under { flex: none; width: 100%; padding-top: 1.25rem; }
  .one {
    --size: calc((var(--r) - 18) * 2px * var(--k));
    position: absolute; width: var(--size); height: var(--size); left: calc(var(--x) * 1px * var(--k) - var(--size) / 2); top: calc(var(--y) * 1px * var(--k) - var(--size) / 2);
    display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 0.35em; padding: 0; isolation: isolate; border-radius: 50%; text-align: center;
    font: 400 max(1rem, calc(var(--r) * var(--k) * 0.075px)) / 1.4 var(--sans); transition: none;
  }
  .one:active { border-radius: 50%; transform: none; }
  .one > svg { position: absolute; z-index: -1; left: 50%; top: 50%; width: calc(var(--r) * 2px * var(--k)); height: calc(var(--r) * 2px * var(--k)); translate: -50% -50%; overflow: visible; }
  .light, .light:hover { background: var(--text); color: var(--bg); }
  .light path { fill: var(--text); }
  .dark { background: var(--raised); touch-action: pan-y; }
  .dark path { fill: var(--raised); }
  .light:disabled { background: var(--card); color: var(--text-3); }
  .light:disabled path { fill: var(--card); }
  .one > :global(.icon) { width: 2.4em; height: 2.4em; }
  .one :global(.word) { color: inherit; font: 800 var(--word, 2.5em)/1.1 var(--display); letter-spacing: -0.01em; }
  /* No room for round things: large text in a small window. */
  .plain > .group, .plain .two { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0.75rem; place-content: stretch; }
  .plain .one { position: static; width: auto; height: auto; padding: 1.25rem 1rem; border-radius: 2rem; font-size: 1rem; scale: 1 !important; }
  .plain svg:first-child { display: none; }
  .plain .one :global(.word) { font-size: 1.4em; }
  @media (forced-colors: active) {
    .one path { fill: none; stroke: CanvasText; stroke-width: 2; }
    .one { border: 0; }
  }
</style>
