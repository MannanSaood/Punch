// The words for things that are over, for Home and History.
import { size, visible } from '../shared/format.ts'
import type { Kind, Past } from '../shared/types.ts'
import { duration, files } from './words.ts'
export { moment } from './words.ts'

export function pastTitle(it: Past): string {
  if (it.files.length) return files(it.files)
  if (it.port) return `Port ${it.port}`
  if (it.kind === 'chat') return 'Chat'
  if (it.kind === 'pair') return 'Pairing'
  if (it.kind === 'hosted_terminal') return 'Terminal on this computer'
  if (it.kind === 'terminal') return 'Terminal'
  if (it.kind === 'hosted_pointer') return 'Pointer of this computer'
  if (it.kind === 'phone') return 'Screen of a phone'
  if (it.kind === 'pointer' || it.kind === 'media') return 'Remote'
  if (it.kind === 'send_clipboard' || it.kind === 'receive_clipboard') return 'Clipboard'
  return 'A code'
}

export function pastWho(it: Past): string {
  const device = it.device ? visible(it.device) : it.guest ? `\u201c${visible(it.guest)}\u201d` : 'someone with a code'
  const verb: Record<Kind, string> = {
    collect: 'From', hand_out: 'Sent to', open: 'With', send: 'Sent to', receive: 'From', share_port: 'Shared with', use_port: 'Of', chat: 'With',
    terminal: 'On', hosted_terminal: 'Used by', media: 'For', pointer: 'For', hosted_pointer: 'Used by', phone: 'Of', hosted_phone: 'Used by', tv: 'On', pair: 'With', send_clipboard: 'Sent to', receive_clipboard: 'From',
  }
  return `${verb[it.kind]} ${device}`
}

export function outcome(it: Past): string {
  const word = { done: 'Done', stopped: 'Stopped', declined: 'Declined', failed: 'Failed' }[it.outcome]
  const traffic = it.traffic ? `, ${size(it.traffic)}` : ''
  const short: Kind[] = ['send', 'receive', 'pair', 'open', 'send_clipboard', 'receive_clipboard']
  const lasted = short.includes(it.kind) ? '' : `, ${duration((Date.parse(it.ended) - Date.parse(it.began)) / 1000)}`
  return `${word}${it.outcome === 'declined' ? '' : lasted}${traffic}${it.unattended ? ', nobody was asked' : ''}`
}

export type Filter = 'all' | 'files' | 'ports' | 'chats' | 'terminals'
const GROUPS: Record<Exclude<Filter, 'all'>, Kind[]> = {
  files: ['send', 'receive'], ports: ['share_port', 'use_port'], chats: ['chat'], terminals: ['terminal', 'hosted_terminal', 'pointer', 'hosted_pointer', 'phone'],
}
export const matches = (it: Past, filter: Filter) => filter === 'all' || GROUPS[filter].includes(it.kind)
