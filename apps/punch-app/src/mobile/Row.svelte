<script lang="ts">
  import Icon, { type IconName } from './Icon.svelte'

  type Props = { icon?: IconName; title: string; note?: string; plain?: boolean; onclick?: () => void }
  let { icon, title, note, plain = false, onclick }: Props = $props()
</script>

{#snippet inside()}
  {#if icon}<Icon name={icon} />{/if}
  <span class="g">
    <span class={['name', { t2: !onclick }]} style:display="block" style:font-weight={plain ? 400 : undefined}>{title}</span>
    {#if note}<span class="n t2" style:display="block" style:overflow-wrap="anywhere">{note}</span>{/if}
  </span>
{/snippet}

{#if onclick}
  <button class="item" {onclick}>{@render inside()}<Icon name="go" size={20} /></button>
{:else}
  <div class="item">{@render inside()}</div>
{/if}
