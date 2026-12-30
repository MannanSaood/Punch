<script lang="ts">
  import { pair } from '../../shared/api.ts'
  import Back from '../Back.svelte'
  import CodeField from '../CodeField.svelte'
  import { useDesk } from '../desk.svelte.ts'

  const desk = useDesk()
</script>

<Back to="devices">All devices</Back>
<h1 id="title" tabindex="-1">Pair a device</h1>
<p class="lead">
  They find each other without a code from then on. You choose at the end what the other one may do.
</p>
<section class="stack tight">
  <h2>Show a code here</h2>
  <p class="note">Then type it on the other device.</p>
  <div><button class="main" onclick={() => desk.begin(pair)}>Show a code</button></div>
</section>
<section class="stack tight">
  <h2>Or enter the code from the other device</h2>
  <CodeField button="Continue" />
</section>
