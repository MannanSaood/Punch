import * as api from '../shared/api.ts'
import type { Edges } from '../shared/types.ts'

/** What is at the top of the screen. */
export const edges = $state<Edges>({ top: 0, hole: null })

/** Lets the app draw behind the status bar. `style.css` keeps everything else
 * below it. */
export function watchEdges() {
  const ask = async () => {
    try {
      Object.assign(edges, await api.edges())
    } catch {
      // The page stays below the status bar then.
    }
    document.documentElement.style.setProperty('--top', `${edges.top}px`)
  }
  void ask()
  // It is somewhere else when the phone lies on its side.
  addEventListener('resize', ask)
  return () => removeEventListener('resize', ask)
}
