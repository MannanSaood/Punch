<script lang="ts">
  // One screen: a title, what it is about, and buttons at the bottom.
  import type { Snippet } from 'svelte'
  import { nav } from './nav.svelte.ts'
  import Icon from './Icon.svelte'
  import { say } from './text.ts'

  type Props = { title: string; children: Snippet; foot?: Snippet; two?: boolean; back?: () => void; beside?: Snippet }
  let { title, children, foot, two = false, back = () => nav.back(), beside }: Props = $props()
</script>

<header class={['top', { root: nav.isTab }]}>
  {#if !nav.isTab}
    <button class="ib" aria-label={say.back} onclick={back}><Icon name="back" /></button>
  {/if}
  <h1 class="h g" tabindex="-1">{title}</h1>
  {@render beside?.()}
</header>
{@render children()}
{#if foot}<div class={['foot', { two }]}>{@render foot()}</div>{/if}
