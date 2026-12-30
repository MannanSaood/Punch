import { formOf, type Form } from '../shared/alive/body.ts'
import type { How } from '../shared/alive/Wall.svelte'
import type { Session, ThisDevice } from '../shared/types.ts'

/** What the drawing of a connection has to show. */
export function drawing(session: Session, here?: ThisDevice) {
  const { kind, state, connection, streams, peer } = session
  const flow = { send: 'out', receive: 'in' }[kind as string] ?? (streams ? 'both' : undefined)
  const how = {
    preparing: 'alone', code: 'alone', calling: 'look', asking: 'ask', question: 'offer', trying: 'knock',
    running: connection === 'relay' ? 'relay' : 'direct', done: 'done',
  }[state.is as string] ?? 'over'
  return {
    how: how as How,
    mine: (here ? formOf(here.name) : 'circle') as Form,
    theirs: (peer ? formOf(peer.name) : 'circle') as Form,
    flow: (state.is === 'running' ? flow : undefined) as 'in' | 'out' | 'both' | undefined,
  }
}
