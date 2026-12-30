import { svelte } from '@sveltejs/vite-plugin-svelte'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url))

// The Tauri command sets this. `npm run build` alone builds the desktop pages.
const android = process.env.TAURI_ENV_PLATFORM === 'android'
const pages: Record<string, string> = { main: at('index.html'), terminal: at('terminal.html') }
// Android asks with native dialogs instead.
if (!android) {
  pages.question = at('question.html')
  pages.sign = at('sign.html')
}

// The app freezes `Object.prototype` (`freezePrototype`), so that no script can
// change what all objects do. After that, `it.toString = ...` throws, and xterm
// has one of those: no terminal would open. This says the same in a way that
// works, and stops the build if a new version has to be looked at again.
const xterm = {
  name: 'xterm-with-frozen-prototype',
  transform(code: string, id: string) {
    if (!/@xterm\/xterm\/lib\/xterm\.mjs/.test(id)) return undefined
    let count = 0
    const fixed = code.replace(/\b(\w+)\.toString=(\w+);/g, (_, object, value) => {
      count += 1
      return `Object.defineProperty(${object},"toString",{value:${value}});`
    })
    if (count !== 1) throw new Error(`xterm sets toString ${count} times, not once`)
    return { code: fixed, map: null }
  },
}

// The app freezes `Object.prototype` (`freezePrototype`), so that no script can
// change what all objects do. After that, `it.toString = ...` throws, and xterm
// has one of those: no terminal would open. This says the same in a way that
// works, and stops the build if a new version has to be looked at again.
const xterm = {
  name: 'xterm-with-frozen-prototype',
  transform(code: string, id: string) {
    if (!/@xterm\/xterm\/lib\/xterm\.mjs/.test(id)) return undefined
    let count = 0
    const fixed = code.replace(/\b(\w+)\.toString=(\w+);/g, (_, object, value) => {
      count += 1
      return `Object.defineProperty(${object},"toString",{value:${value}});`
    })
    if (count !== 1) throw new Error(`xterm sets toString ${count} times, not once`)
    return { code: fixed, map: null }
  },
}

export default defineConfig({
  plugins: [svelte(), xterm],
  // Or `npm run dev` would use it without the change.
  optimizeDeps: { exclude: ['@xterm/xterm'] },
  resolve: { alias: { '#main': at(android ? 'src/mobile/Main.svelte' : 'src/desktop/Main.svelte') } },
  clearScreen: false,
  envPrefix: ['VITE_', 'TAURI_ENV_PLATFORM'],
  // Tauri looks here. On a phone, it sets the address of this computer.
  server: { port: 1420, strictPort: true, host: process.env.TAURI_DEV_HOST || 'localhost' },
  build: {
    target: 'es2022',
    // Inlined scripts and fonts would break the content security policy.
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    rollupOptions: { input: pages },
  },
})
