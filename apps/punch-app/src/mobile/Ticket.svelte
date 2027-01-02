<script lang="ts">
  // A code, for a camera and to read.
  import Qr from '../shared/Qr.svelte'

  let { code }: { code: string } = $props()
  /** Read one by one, and not as a number. */
  const spelled = $derived(code.replaceAll('-', ',').split('').join(' '))
</script>

<div class="ticket">
  <div class="scan"><Qr {code} /></div>
  <p class="code"><span class="sr">{spelled}</span><span aria-hidden="true">{#each code as letter, index}<i style:--n={index}>{letter}</i>{/each}</span></p>
</div>

<style>
  .ticket { margin-inline: -4px; padding: 18px 4px; border-radius: 28px; background: var(--card); text-align: center; overflow: hidden; }
  /* Large enough for the camera of another phone. */
  .scan { width: min(62cqw, 32dvh, 280px); min-width: 150px; margin: 0 auto 14px; }
  .ticket i { font-style: normal; display: inline-block; animation: drop .55s calc(var(--n) * 28ms) var(--spring) backwards; }
  @keyframes drop { from { transform: translateY(-.7em) scale(.7); opacity: 0; } }
  @media (max-height: 480px) and (orientation: landscape) {
    .ticket { display: flex; align-items: center; justify-content: center; gap: 20px; }
    .scan { margin: 0; }
    .ticket .code { font-size: calc(min(100cqw - 280px, 400px) / 7.25 / var(--z)); }
  }
</style>
