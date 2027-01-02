<script lang="ts">
  let { code }: { code: string } = $props()
</script>

<!-- Letter by letter, or a screen reader makes words of it. -->
<div class="wide"><p class="big-code"><span aria-hidden="true">{#each code as letter, index}<i style:--n={index}>{letter}</i>{/each}</span><span class="sr">Code {[...code].join(' ')}</span></p></div>
