<script lang="ts">
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import type { Device } from '../shared/types.ts'
  import Icon, { type IconName } from './Icon.svelte'

  type Props = {
    icon?: IconName
    title: string
    note?: string
    /** Shows its own shape: full if it can be reached, and a line if not. */
    device?: Device
    near?: boolean
    disabled?: boolean
    /** It can be chosen, together with others. */
    ticked?: boolean
    onclick?: () => void
  }
  let { icon, title, note, device, near = true, disabled = false, ticked, onclick }: Props = $props()
</script>

{#snippet inside()}
  {#if device}
    <Shape is={formOf(device.name)} look={near ? 'full' : 'line'} alive={near} size={2.75}>
      <Icon name={device.platform === 'android' || device.platform === 'ios' ? 'phone' : 'devices'} size={20} />
    </Shape>
  {:else if icon}<span class="ic"><Icon name={icon} size={20} /></span>{/if}
  <span class="g">
    <span class="name" style:display="block">{title}</span>
    {#if note}<span class="n t2" style:display="block" style:overflow-wrap="anywhere">{note}</span>{/if}
  </span>
{/snippet}

{#if onclick}
  <button class="item" {disabled} {onclick} role={ticked === undefined ? undefined : 'checkbox'} aria-checked={ticked}>
    {@render inside()}
    {#if ticked !== undefined}<span class={['tick-box', { ticked }]}>{#if ticked}<Icon name="ok" size={16} />{/if}</span>
    {:else if !disabled}<Icon name="go" size={18} />{/if}
  </button>
{:else}
  <div class="item">{@render inside()}</div>
{/if}

<style>
  .tick-box { width: 28px; height: 28px; flex: none; display: grid; place-items: center; border: 2px solid var(--control); border-radius: 14px; transition: border-radius .5s var(--spring), background .15s, border-color .15s; }
  .ticked { background: var(--text); border-color: var(--text); color: var(--bg); border-radius: 9px; }
</style>
