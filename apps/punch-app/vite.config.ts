import { svelte } from '@sveltejs/vite-plugin-svelte'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url))

// The Tauri command sets this. `npm run build` alone builds the desktop pages.
const android = process.env.TAURI_ENV_PLATFORM === 'android'
const pages: Record<string, string> = { main: at('index.html'), terminal: at('terminal.html') }
// Android asks with native dialogs instead.
if (!android) pages.question = at('question.html')

export default defineConfig({
  plugins: [svelte()],
  resolve: {
    alias: {
      '#main': at(android ? 'src/mobile/Main.svelte' : 'src/desktop/Main.svelte'),
      '#terminal': at(android ? 'src/mobile/Terminal.svelte' : 'src/shared/Terminal.svelte'),
    },
  },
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
