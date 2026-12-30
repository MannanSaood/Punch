<script lang="ts">
  // The same code as next to it, for a camera. Always dark on light, because
  // many scanners cannot read it the other way round. It has no name of its own
  // for screen readers beyond that: the code is there as text.
  import { qrPath } from './qr.ts'

  let { code }: { code: string } = $props()
  const drawn = $derived(qrPath(code))
</script>

<svg class="qr" viewBox="0 0 {drawn.size} {drawn.size}" role="img" aria-label="QR code with this code" shape-rendering="crispEdges"><path d={drawn.path} /></svg>

<style>
  .qr { display: block; width: 100%; height: auto; aspect-ratio: 1; border-radius: 8%; background: #f0ece4; forced-color-adjust: none; }
  path { fill: #080808; }
</style>
