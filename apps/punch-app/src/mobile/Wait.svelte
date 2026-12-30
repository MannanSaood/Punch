<script lang="ts">
  // Something that takes a moment and that nobody can measure.
  import type { Snippet } from 'svelte'
  import Shape from '../shared/alive/Shape.svelte'
  import Wall, { type How } from '../shared/alive/Wall.svelte'
  import type { Form } from '../shared/alive/body.ts'

  type Props = { title: string; text: string; scene?: { how: How; mine: Form; theirs: Form }; children?: Snippet }
  let { title, text, scene, children }: Props = $props()
</script>

<div class="scroll">
  <div class="center stack">
    <div class="wait" role="progressbar" aria-label={title}>
      {#if scene}<Wall {...scene} />
      {:else}<Shape turns={['cookie', 'pill', 'clover', 'gem', 'sun', 'triangle']} size={6} />{/if}
    </div>
    <p class="t2" role="status">{text}</p>
    {@render children?.()}
  </div>
</div>

<style>
  .wait { width: 100%; display: grid; place-items: center; }
</style>
