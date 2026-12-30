// Writes `latest.json`, where installed apps look for a new version. Refuses if
// a file or its signature is missing, or if an installed app would not accept
// it: another key than the one in the app, or no version in the signature.
// A trial, such as 1.2.3-rc.1, is only checked. Installed apps never see one.
//
//   node app-update-file.ts <folder> <version> <address of the folder> <tauri.conf.json>
import { createHash, createPublicKey, verify } from 'node:crypto'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const PLATFORMS: Record<string, RegExp> = {
  'windows-x86_64': /_x64-setup\.exe$/,
  'darwin-aarch64': /_aarch64\.app\.tar\.gz$/,
  'linux-x86_64': /_amd64\.AppImage$/,
}
const lines = (base64: string) => Buffer.from(base64, 'base64').toString('utf8').split('\n')
const bytes = (base64 = '') => Buffer.from(base64, 'base64')

/** Checks a file like an installed app does (minisign), and returns the comment
 * that is signed with it. */
function signedComment(file: Buffer, signature: string, pubkey: string) {
  const key = bytes(lines(pubkey)[1])
  const [, first, comment = '', second] = lines(signature)
  const own = bytes(first)
  // Two letters for the kind, eight for the number of the key, then the rest.
  if (!own.subarray(2, 10).equals(key.subarray(2, 10))) throw Error('it is signed with another key than the one in the app')
  if (own.subarray(0, 2).toString() !== 'ED') throw Error('it has an old kind of signature')
  const spki = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), key.subarray(10)])
  const publicKey = createPublicKey({ key: spki, format: 'der', type: 'spki' })
  const said = comment.replace('trusted comment: ', '')
  const holds = (data: Buffer, by: Buffer) => verify(null, data, publicKey, by)
  if (!holds(createHash('blake2b512').update(file).digest(), own.subarray(10))) throw Error('its signature is wrong')
  if (!holds(Buffer.concat([own.subarray(10), Buffer.from(said)]), bytes(second))) throw Error('the signature of its version is wrong')
  return said
}

export function updateFile(folder: string, version: string, address: string, pubkey: string) {
  if (!pubkey) throw Error('the app has no key, so it would never look')
  if (pubkey !== pubkey.trim()) throw Error('there is a space around the key in the app, which it does not accept')
  if (!/^\d+\.\d+\.\d+(-[\w.]+)?$/.test(version)) throw Error(`apps only take versions like 1.2.3, not ${version}`)
  const files = readdirSync(folder)
  const platforms = Object.entries(PLATFORMS).map(([platform, name]) => {
    const found = files.filter((it) => name.test(it))
    if (found.length !== 1) throw Error(`${platform}: one file is needed, and there are ${found.length}`)
    const file = found[0]!
    if (!files.includes(`${file}.sig`)) throw Error(`${file} is not signed`)
    const signature = readFileSync(join(folder, `${file}.sig`), 'utf8').trim()
    let comment
    try {
      comment = signedComment(readFileSync(join(folder, file)), signature, pubkey)
    } catch (error) {
      throw Error(`${file}: ${(error as Error).message}`)
    }
    if (!comment.split('\t').includes(`version:${version}`)) throw Error(`the signature of ${file} is not for ${version}`)
    return [platform, { signature, url: `${address}/${encodeURIComponent(file)}` }]
  })
  return { version, pub_date: new Date().toISOString(), platforms: Object.fromEntries(platforms) }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [folder, version, address, config] = process.argv.slice(2)
  if (!config) throw Error('see the start of this file')
  const { pubkey } = JSON.parse(readFileSync(config, 'utf8')).plugins.updater
  const all = updateFile(folder!, version!, address!, pubkey)
  if (!version!.includes('-')) writeFileSync(join(folder!, 'latest.json'), `${JSON.stringify(all, null, 2)}\n`)
}
