<script lang="ts">
  // Everything that Punch does, on the first screen. "Send" and "Receive" fit
  // into each other like the two sides of a connection: whoever turns one of
  // them turns both.
  import { onMount } from 'svelte'
  import { waves } from '../shared/alive/body.ts'
  import { animate, awake, onwake, Spring, still } from '../shared/alive/motion.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import { say } from './text.ts'

  /** `busy` turns them faster, because something runs. */
  let { off = false, busy = false }: { off?: boolean; busy?: boolean } = $props()

  const COUNT = 8
  const [SEND, GET] = [138, 122]
  const FAR = 264
  const small: ['chat' | 'terminal' | 'ports', IconName][] = [['chat', 'chat'], ['terminal', 'terminal'], ['ports', 'port']]

  let wide = $state(0)
  let high = $state(0)
  // On its side, a phone has room only next to each other.
  const lying = $derived(wide > high * 1.5)
  const lean = $derived(lying ? 0.26 : 1.05)
  const [x, y] = $derived([SEND + FAR * Math.cos(lean), SEND + FAR * Math.sin(lean)])
  const [width, height] = $derived([x + GET, Math.max(y + GET, SEND * 2)])
  const scale = $derived(Math.max(0.5, Math.min(wide / width, high / height, 1.2)))

  // ─── What moves ───

  const lines: SVGElement[] = []
  const places: HTMLElement[] = []
  const sizes = [0, 1, 2, 3, 4].map(() => new Spring(still() ? 1 : 0.7, 260, 13))
  let turn = 0.2
  let speed = still() ? 0 : 2.4
  let held: { index: number; at: number; far: number } | undefined

  function draw() {
    // Where they meet, a wave of one lies between two waves of the other.
    const meet = COUNT * (lean - turn)
    const other = lean + Math.PI - (Math.PI - meet) / COUNT
    const turns = [turn, other, turn, -turn, turn]
    lines.forEach((it, index) => it?.setAttribute('transform', `rotate(${((turns[index]! * 180) / Math.PI).toFixed(2)})`))
    places.forEach((it, index) => it && (it.style.scale = sizes[index]!.now.toFixed(4)))
  }
  function frame(step: number) {
    const rest = !awake() ? 0 : busy ? 0.5 : 0.07
    if (!held?.far) {
      speed += (rest - speed) * Math.min(step * 2.2, 1)
      turn += speed * step
    }
    const swings = sizes.map((it) => it.step(step)).some(Boolean)
    draw()
    return swings || !!held || Math.abs(speed) > 0.004
  }
  const wake = () => (still() ? draw() : animate(frame))
  $effect(() => {
    void [lean, busy]
    draw()
    wake()
  })
  onMount(() => {
    for (const it of sizes) it.to = 1
    const stop = onwake(wake)
    const gone = () => letGo()
    addEventListener('pointerup', gone)
    addEventListener('pointercancel', gone)
    return () => {
      stop()
      removeEventListener('pointerup', gone)
      removeEventListener('pointercancel', gone)
    }
  })
  // The clock forgets it with this screen.
  $effect(() => animate(() => false))

  /** Where the finger is, as an angle around the middle of what it holds. */
  function around(event: PointerEvent, index: number) {
    const box = places[index]!.getBoundingClientRect()
    return Math.atan2(event.clientY - box.y - box.height / 2, event.clientX - box.x - box.width / 2)
  }
  function hold(event: PointerEvent, index: number) {
    if (off || still()) return
    held = { index, at: around(event, index), far: 0 }
    sizes[index]!.to = 0.92
    speed += index === 1 || index === 3 ? -1.6 : 1.6
    wake()
  }
  function drag(event: PointerEvent) {
    if (!held) return
    const at = around(event, held.index)
    let by = at - held.at
    if (by > Math.PI) by -= Math.PI * 2
    if (by < -Math.PI) by += Math.PI * 2
    held.at = at
    held.far += Math.abs(by)
    if (held.index === 1 || held.index === 3) by = -by
    turn += by
    speed = speed * 0.7 + by * 60 * 0.3
  }
  let dragged = false
  function letGo() {
    if (!held) return
    dragged = held.far > 0.35
    sizes[held.index]!.to = 1
    held = undefined
    speed = Math.max(-9, Math.min(9, speed))
    setTimeout(() => (dragged = false))
  }
  // Who turned it did not want to open anything.
  const open = (at: 'send' | 'receive' | 'chat' | 'terminal' | 'ports') => () => dragged || nav.go({ at })
</script>

<svelte:window onpointermove={drag} />

{#snippet shape(index: number, size: number, waveHigh: number)}
  <svg viewBox="-{size} -{size} {size * 2} {size * 2}" aria-hidden="true"><path bind:this={lines[index]} d={waves(COUNT, size, waveHigh)} /></svg>
{/snippet}

<div class={['start', { lying }]} style:--k={scale}>
  <div class="room" bind:clientWidth={wide} bind:clientHeight={high}>
    <div class="pair" style:width="{width * scale}px" style:height="{height * scale}px">
      <button class="one send" disabled={off} bind:this={places[0]} onpointerdown={(it) => hold(it, 0)} onclick={open('send')} style:--r={SEND} style:--x={SEND} style:--y={SEND}>
        {@render shape(0, SEND, 9)}<Icon name="up" size={58 * scale} weight={1.7} /><span>{say.home.send}</span>
      </button>
      <button class="one get" disabled={off} bind:this={places[1]} onpointerdown={(it) => hold(it, 1)} onclick={open('receive')} style:--r={GET} style:--x={x} style:--y={y}>
        {@render shape(1, GET, 9)}<Icon name="down" size={46 * scale} weight={1.7} /><span>{say.home.receive}</span>
      </button>
    </div>
  </div>
  <div class="more">
    {#each small as [at, icon], index (at)}
      <button disabled={off} onpointerdown={(it) => hold(it, index + 2)} onclick={open(at)}>
        <span class="little" bind:this={places[index + 2]}>{@render shape(index + 2, 38, 3)}<Icon name={icon} size={26} weight={1.7} /></span>
        {say.home[at]}
      </button>
    {/each}
  </div>
</div>

<style>
  .start { flex: 1 0 auto; display: flex; flex-direction: column; gap: 20px; padding-bottom: 14px; }
  /* The pair takes what is left, and asks for nothing itself. */
  .room { flex: 1; min-height: 215px; position: relative; }
  .pair { position: absolute; left: 50%; top: 50%; translate: -50% -50%; }
  button { touch-action: pan-y; }
  /* The button is round and reaches to the inner end of the waves. */
  .one {
    --size: calc((var(--r) - 18) * 2px * var(--k));
    position: absolute; width: var(--size); height: var(--size); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: calc(6px * var(--k));
    left: calc(var(--x) * 1px * var(--k) - var(--size) / 2); top: calc(var(--y) * 1px * var(--k) - var(--size) / 2); isolation: isolate;
  }
  :global(main) .one { border-radius: 50%; }
  .one > :global(svg:first-child) { position: absolute; z-index: -1; left: 50%; top: 50%; width: calc(var(--r) * 2px * var(--k)); height: calc(var(--r) * 2px * var(--k)); translate: -50% -50%; overflow: visible; }
  :global(main) .send { background: var(--text); color: var(--bg); font: 800 calc(max(46px * var(--k), 14px * var(--s)) / var(--z)) / 1.05 var(--display); }
  :global(main) .get { background: var(--raised); color: var(--text); font: 800 calc(max(34px * var(--k), 14px * var(--s)) / var(--z)) / 1.05 var(--display); }
  .send path { fill: var(--text); }
  .get path { fill: var(--raised); }
  :global(main) .one:disabled { background: var(--card); color: var(--text-3); }
  .one:disabled path { fill: var(--card); }
  .more { flex: none; display: grid; grid-template-columns: repeat(3, 1fr); }
  :global(main) .more button { display: grid; justify-items: center; align-content: start; gap: 8px; min-height: 84px; text-align: center; font: 600 .875rem/1.3 var(--sans); color: var(--text-2); border-radius: 24px; }
  :global(main) .more button:disabled { color: var(--text-3); }
  .little { position: relative; width: 76px; height: 76px; display: grid; place-items: center; color: var(--text); isolation: isolate; }
  .little > :global(svg:first-child) { position: absolute; z-index: -1; inset: 0; width: 100%; height: 100%; overflow: visible; }
  .little path { fill: var(--raised); }
  .more button:disabled .little { color: var(--text-3); }
  .lying { flex-direction: row; align-items: center; min-height: 150px; padding-bottom: 0; }
  .lying .room { align-self: stretch; min-height: 0; }
  .lying .more { flex: 0 0 44%; }
  /* Large text needs the whole width for each. */
  :global(.big) .start:not(.lying) .more { grid-template-columns: 1fr; gap: 4px; }
  :global(.big main) .start:not(.lying) .more button { display: flex; align-items: center; gap: 16px; min-height: 64px; }
  :global(.big) .start:not(.lying) .little { width: 60px; height: 60px; }
  :global(.big) .room { min-height: 330px; }
  :global(.big) .lying .room { min-height: 0; }
</style>
