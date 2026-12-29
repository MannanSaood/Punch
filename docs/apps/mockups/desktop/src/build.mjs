// Builds the three self-contained mockups:  node src/build.mjs
import { readFileSync as r, writeFileSync as w } from 'node:fs'
const at = p => new URL(p, import.meta.url)
const read = p => r(at(p), 'utf8')
const font = f => r(at('fonts/' + f)).toString('base64')
const face = (n, wt, f) => `@font-face{font-family:'${n}';font-weight:${wt};font-display:block;src:url(data:font/woff;base64,${font(f)}) format('woff')}`
const fonts = [face('Cinzel', '400 900', 'Cinzel.woff'), face('Courier Prime', 400, 'CourierPrime-Regular.woff'), face('Courier Prime', 700, 'CourierPrime-Bold.woff')].join('\n')
const own = f => read('fonts/' + f).split('\n')[0]
for (const [id, file, title] of [['d1', 'd1-sidebar', 'D1 Sidebar workspace'], ['d2', 'd2-three-panes', 'D2 Three panes, devices first'], ['d3', 'd3-compact', 'D3 Compact tray app']])
  w(at(`../${file}.html`), `<!DOCTYPE html>
<html lang="en">
<!-- Built by src/build.mjs. Edit the files in src/, not this one.
Fonts are embedded under the SIL Open Font License 1.1 (full text in src/fonts/).
Cinzel: ${own('Cinzel-OFL.txt')}
Courier Prime: ${own('CourierPrime-OFL.txt')} -->
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Punch desktop mockup: ${title}</title>
<style>
${fonts}
${read('shared.css')}
${read(id + '.css')}
</style>
</head>
<body>
<header id="pv" aria-label="Mockup controls"></header>
<div id="desk"></div>
<div id="live" class="sr" aria-live="polite"></div>
<script>
${read('shared.js')}
${read(id + '.js')}
boot()
</script>
</body>
</html>
`)
