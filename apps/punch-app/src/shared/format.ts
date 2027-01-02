import type { Session } from './types.ts'

const HIDDEN =
  /[\p{Cc}\p{Cf}\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2028\u2029\u2800\u3164\uffa0]|[\u{e0000}-\u{e007f}]/gu

/** For every name that somebody else wrote: file, device, port and program.
 * Characters that cannot be seen, or that change the order of others, become a
 * mark. Without it, `invoice\u202efdp.exe` looks like `invoiceexe.pdf`. */
export const visible = (name: string) => name.replace(HIDDEN, '\ufffd')

/** Splits a name so that its ending stays visible when the rest wraps. */
export function ending(name: string): [string, string] {
  const shown = visible(name)
  const dot = shown.lastIndexOf('.')
  return dot > 0 ? [shown.slice(0, dot), shown.slice(dot)] : [shown, '']
}

export function size(bytes: number): string {
  let [value, unit] = [bytes, 'bytes']
  for (const next of ['KB', 'MB', 'GB', 'TB']) {
    if (value < 999.95) break
    value /= 1000
    unit = next
  }
  return unit === 'bytes' ? `${bytes} bytes` : `${value.toFixed(1)} ${unit}`
}

const OVER = ['done', 'stopped', 'declined', 'failed']
export const isOver = (session: Session) => OVER.includes(session.state.is)

/** How much of it is there, from 0 to 100. */
export const level = ({ state, progress }: Session) =>
  state.is === 'done' ? 100 : progress?.total ? Math.floor((progress.done / progress.total) * 100) : 0

/** The words of the design rules for a connection. */
export const connection = (session: Session) =>
  session.state.is === 'trying'
    ? 'Trying a direct connection'
    : session.connection === 'direct'
      ? 'Direct'
      : session.connection === 'relay'
        ? 'Through a relay (encrypted)'
        : ''

export const bytes = (text: string) => new TextEncoder().encode(text).length
