<script lang="ts">
  // One screen: a title, what it is about, and buttons at the bottom.
  import type { Snippet } from 'svelte'
  import { nav, type Tab } from './nav.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { say } from './text.ts'

  type Props = { title: string; children: Snippet; foot?: Snippet; two?: boolean; back?: () => void }
  let { title, children, foot, two = false, back = () => nav.back() }: Props = $props()

  const tabs: [Tab, IconName][] = [['home', 'home'], ['devices', 'devices'], ['history', 'history'], ['settings', 'settings']]
</script>

<header class={['top', { root: nav.isTab }]}>
  {#if !nav.isTab}
    <button class="ib" aria-label={say.back} onclick={back}><Icon name="back" /></button>
  {/if}
  <h1 class="h g" tabindex="-1">{title}</h1>
</header>
{@render children()}
{#if foot}<div class={['foot', { two }]}>{@render foot()}</div>{/if}
{#if nav.isTab}
  <nav class="tabs" aria-label={say.tabsLabel}>
    {#each tabs as [at, icon] (at)}
      <button aria-current={nav.now.at === at ? 'page' : undefined} onclick={() => nav.tab(at)}>
        <Icon name={icon} size={22} /><span>{say.tabs[at]}</span>
      </button>
    {/each}
  </nav>
{/if}
