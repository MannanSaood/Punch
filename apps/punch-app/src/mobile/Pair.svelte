<script lang="ts">
  import * as api from '../shared/api.ts'
  import { start } from './app.svelte.ts'
  import CodeEntry from './CodeEntry.svelte'
  import { say } from './text.ts'
</script>

<CodeEntry title={say.pair.title} text={say.pair.text} note={say.pair.next}>
  <p class="t2">{say.pair.showNote}</p>
  <button type="button" class="btn s" onclick={() => start(api.pair)}>{say.pair.show}</button>
</CodeEntry>
