// The text size of Punch, besides the one of the system. Every window has its own
// page, and all of them read the same number.
const KEY = 'punch-text-size'
export const sizes = [100, 125, 150, 175, 200]

export function textSize(): number {
  const saved = Number(localStorage.getItem(KEY))
  return sizes.includes(saved) ? saved : 100
}

export function setTextSize(size: number) {
  localStorage.setItem(KEY, String(size))
  document.documentElement.style.fontSize = `${size}%`
}

/** Ctrl or Cmd with +, - or 0. */
export function textKey(event: KeyboardEvent): number | undefined {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return undefined
  const at = sizes.indexOf(textSize())
  if (event.key === '0') return sizes[0]
  if (event.key === '+' || event.key === '=') return sizes[Math.min(at + 1, sizes.length - 1)]
  if (event.key === '-') return sizes[Math.max(at - 1, 0)]
  return undefined
}

setTextSize(textSize())
