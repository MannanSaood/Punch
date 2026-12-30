<script lang="ts">
  let { title, text = '' }: { title: string; text?: string } = $props()
</script>

<div class="err" role="alert">
  <p class="b chosen">{title}</p>
  {#if text}<p class="n t2 chosen">{text}</p>{/if}
</div>
