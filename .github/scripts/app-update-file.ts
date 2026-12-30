// Writes `latest.json`, where installed apps look for a new version. Refuses if
// a file or its signature is missing, or if an installed app would not accept
// it: another key than the one in the app, or no version in the signature.
//
//   node app-update-file.ts <folder> <version> <address of the folder> <tauri.conf.json>
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

const PLATFORMS: Record<string, RegExp> = {
  'windows-x86_64': /_x64-setup\.exe$/,
  'darwin-aarch64': /_aarch64\.app\.tar\.gz$/,
  'linux-x86_64': /_amd64\.AppImage$/,
}
const text = (base64: string) => Buffer.from(base64.trim(), 'base64').toString('utf8')
/** The number of the key: after two letters for the kind. */
const keyOf = (lines: string) => Buffer.from(lines.split('\n')[1] ?? '', 'base64').subarray(2, 10).toString('hex')

export function updateFile(folder: string, version: string, address: string, pubkey: string) {
  if (!pubkey) throw Error('the app has no key, so it would never look')
  const files = readdirSync(folder)
  const platforms = Object.entries(PLATFORMS).map(([platform, name]) => {
    const found = files.filter((it) => name.test(it))
    if (found.length !== 1) throw Error(`${platform}: one file is needed, and there are ${found.length}`)
    const file = found[0]!
    if (!files.includes(`${file}.sig`)) throw Error(`${file} is not signed`)
    const signature = readFileSync(join(folder, `${file}.sig`), 'utf8').trim()
    if (keyOf(text(signature)) !== keyOf(text(pubkey))) throw Error(`${file} is signed with another key than the one in the app`)
    if (!text(signature).split(/[\t\n]/).includes(`version:${version}`)) throw Error(`the signature of ${file} is not for ${version}`)
    return [platform, { signature, url: `${address}/${encodeURIComponent(file)}` }]
  })
  return { version, pub_date: new Date().toISOString(), platforms: Object.fromEntries(platforms) }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [folder, version, address, config] = process.argv.slice(2)
  if (!config) throw Error('see the start of this file')
  const { pubkey } = JSON.parse(readFileSync(config, 'utf8')).plugins.updater
  const all = updateFile(folder!, version!, address!, pubkey)
  writeFileSync(join(folder!, 'latest.json'), `${JSON.stringify(all, null, 2)}\n`)
}
