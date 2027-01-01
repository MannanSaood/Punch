<script lang="ts">
  // The same field as under "Receive", where nobody looked for it who wanted a
  // port or a chat. Any code works in it.
  import CodeField from './CodeField.svelte'

  let { button }: { button: string } = $props()
</script>

<div class="box stack tight">
  <h2 class="label">Have a code?</h2>
  <CodeField {button} />
</div>

<style>
  div { width: fit-content; max-width: 100%; border-radius: 2rem; }
  h2 { padding-left: 0.75rem; }
  div :global(.enter) { justify-items: start; }
</style>
