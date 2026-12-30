import assert from 'node:assert/strict'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { updateFile } from '../../../.github/scripts/app-update-file.ts'
import { KEY, SIGNATURE, VERSION } from './update.ts'

const read = (path: string) => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'))

test('the file for updates has every platform, and refuses what an app would refuse', () => {
  const folder = mkdtempSync(join(tmpdir(), 'punch-update-'))
  try {
    const make = (version = VERSION, key = KEY) => updateFile(folder, version, 'https://example.org/v2.0.0', key)
    const names = ['Punch_2.0.0_x64-setup.exe', 'Punch_2.0.0_aarch64.app.tar.gz', 'Punch_2.0.0_amd64.AppImage']
    for (const name of names) writeFileSync(join(folder, name), 'test')
    assert.throws(() => make(), /not signed/)
    for (const name of names) writeFileSync(join(folder, `${name}.sig`), `${SIGNATURE}\n`)
    const { version, platforms } = make()
    assert.equal(version, '2.0.0')
    assert.deepEqual(Object.keys(platforms).toSorted(), ['darwin-aarch64', 'linux-x86_64', 'windows-x86_64'])
    assert.deepEqual(platforms['windows-x86_64'], { signature: SIGNATURE, url: 'https://example.org/v2.0.0/Punch_2.0.0_x64-setup.exe' })
    assert.throws(() => make('2.0.1'), /not for 2.0.1/)
    assert.throws(() => make(VERSION, ''), /no key/)
    const other = Buffer.from(Buffer.from(KEY, 'base64').toString().replace('RWTX', 'RWTY')).toString('base64')
    assert.throws(() => make(VERSION, other), /another key/)
    assert.throws(() => make(VERSION, ` ${KEY}`), /space/)
    writeFileSync(join(folder, names[1]!), 'tesT')
    assert.throws(() => make(), /signature is wrong/)
    rmSync(join(folder, names[1]!))
    assert.throws(() => make(), /darwin-aarch64/)
  } finally {
    rmSync(folder, { recursive: true })
  }
})

test('an app only takes updates that are signed for their version, over https', () => {
  const { pubkey, endpoints, ...rest } = read('../src-tauri/tauri.conf.json').plugins.updater
  assert.deepEqual(rest, { requireSignedVersion: true })
  assert.deepEqual(endpoints, ['https://github.com/MannanSaood/Punch/releases/latest/download/latest.json'])
  assert.equal(typeof pubkey, 'string')
  // Building must never need the private key: the job `sign` signs what is built.
  assert.equal(read('../src-tauri/tauri.conf.json').bundle.createUpdaterArtifacts, undefined)
})
