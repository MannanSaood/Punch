<script lang="ts">
  // Who gets something: whoever has the code, or a paired device.
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { isPhone } from './words.ts'

  let { label, to = $bindable() }: { label: string; to: string } = $props()
  const desk = useDesk()
  const id = $props.id()
  const near = (device: string) =>
    desk.reachable && !desk.reachable.includes(device) ? 'Not reachable now' : ''
</script>

<div class="stack tight">
  <h2 class="title" id="{id}-label">{label}</h2>
  <div class="tiles" role="radiogroup" aria-labelledby="{id}-label">
    <label class="tile">
      <input type="radio" name={id} value="" bind:group={to} />
      <Shape is="circle" look={to ? 'soft' : 'full'} size={5.75}><Icon name="code" /></Shape>
      <b>Anyone with a code</b>
    </label>
    {#each desk.punch.devices as device (device.id)}
      <label class="tile">
        <input type="radio" name={id} value={device.id} bind:group={to} />
        <Shape is={formOf(device.name)} look={to === device.id ? 'full' : 'soft'} size={5.75} alive={to === device.id}><Icon name={isPhone(device.platform) ? 'phone' : 'computer'} /></Shape>
        <span class="name">{visible(device.name)}</span>
        <span class="note">{near(device.id)}</span>
      </label>
    {/each}
  </div>
</div>

<style>
  .tiles { --least: 6.75rem; gap: 0.5rem; }
</style>
