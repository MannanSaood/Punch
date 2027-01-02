// A remote control has four arrows and a button. Everything that can be chosen
// is in one column here, so an arrow goes to the next one.

const STEPS: Record<string, number> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }

/** Where an arrow leads, of `count` in a column. It stops at both ends. */
export function next(key: string, now: number, count: number): number | undefined {
  const step = STEPS[key]
  if (!step || !count) return undefined
  return now < 0 ? 0 : Math.min(Math.max(now + step, 0), count - 1)
}

export function pressed(event: KeyboardEvent) {
  const all = [...document.querySelectorAll<HTMLButtonElement>('main button:not(:disabled)')]
  const to = next(event.key, all.indexOf(document.activeElement as HTMLButtonElement), all.length)
  if (to === undefined) return
  // The web view would look for the next one by itself.
  event.preventDefault()
  all[to]?.focus()
  all[to]?.scrollIntoView({ block: 'nearest' })
}
