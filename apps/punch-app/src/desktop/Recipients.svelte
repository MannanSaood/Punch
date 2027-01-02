<script lang="ts">
  // Who gets something: whoever has the code, or paired devices.
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { isPhone } from './words.ts'

  /** `to` has nobody in it if a code is wanted. */
  let { label, to = $bindable(), several = false }: { label: string; to: string[]; several?: boolean } = $props()
  const type = $derived(several ? 'checkbox' : 'radio')
  const desk = useDesk()
  const id = $props.id()
  const near = (device: string) =>
    desk.reachable && !desk.reachable.includes(device) ? 'Not reachable now' : ''

  function choose(event: Event & { currentTarget: HTMLInputElement }, device: string) {
    if (!device) {
      to = []
      // Clicked again, it stays.
      event.currentTarget.checked = true
    } else if (!several) to = [device]
    else to = to.includes(device) ? to.filter((it) => it !== device) : [...to, device]
  }
</script>

<div class="stack tight">
  <h2 class="title" id="{id}-label">{label}</h2>
  <div class="tiles" role={several ? 'group' : 'radiogroup'} aria-labelledby="{id}-label">
    <label class="tile">
      <input {type} name={id} value="" checked={!to.length} onchange={(event) => choose(event, '')} />
      <Shape is="circle" look={to.length ? 'soft' : 'full'} size={5.75}><Icon name="code" /></Shape>
      <b>Anyone with a code</b>
    </label>
    {#each desk.punch.devices as device (device.id)}
      <label class="tile">
        <input {type} name={id} value={device.id} checked={to.includes(device.id)} onchange={(event) => choose(event, device.id)} />
        <Shape is={formOf(device.name)} look={to.includes(device.id) ? 'full' : 'soft'} size={5.75} alive={to.includes(device.id)}><Icon name={isPhone(device.platform) ? 'phone' : 'computer'} /></Shape>
        <span class="name">{visible(device.name)}</span>
        <span class="note">{near(device.id)}</span>
      </label>
    {/each}
  </div>
</div>

<style>
  .tiles { --least: 6.75rem; gap: 0.5rem; }
</style>
