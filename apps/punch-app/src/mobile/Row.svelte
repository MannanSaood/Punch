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
    onclick?: () => void
  }
  let { icon, title, note, device, near = true, disabled = false, onclick }: Props = $props()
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
  <button class="item" {disabled} {onclick}>{@render inside()}{#if !disabled}<Icon name="go" size={18} />{/if}</button>
{:else}
  <div class="item">{@render inside()}</div>
{/if}
