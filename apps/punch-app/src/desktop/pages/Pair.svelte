<script lang="ts">
  import { pair } from '../../shared/api.ts'
  import Back from '../Back.svelte'
  import CodeField from '../CodeField.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import Two from '../Two.svelte'

  const desk = useDesk()
  let letters = $state(0)
</script>

<Back to="devices" label="Devices" title="Pair a device" />
<div class="fill two">
  <Two act={() => desk.begin(pair)} {letters}>
    {#snippet first()}
      <Icon name="code" />
      <span class="word">Show a code</span>
    {/snippet}
    {#snippet second()}
      <Icon name="devices" />
      <h2 class="word">Enter a code</h2>
      <CodeField button="Continue" bind:letters />
    {/snippet}
  </Two>
</div>

<style>
  .two { flex: 1 0 auto; display: flex; flex-direction: column; }
  .word { --word: 1.7em; max-width: 7em; }
</style>
