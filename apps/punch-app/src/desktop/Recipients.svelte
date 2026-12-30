<script lang="ts">
  // Who gets something: whoever has the code, or a paired device.
  import { visible } from '../shared/format.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { isPhone, system } from './words.ts'

  let { label, note, to = $bindable() }: { label: string; note: string; to: string } = $props()
  const desk = useDesk()
  const id = $props.id()
  const near = (device: string) =>
    desk.reachable ? (desk.reachable.includes(device) ? ', reachable now' : ', not reachable now') : ''
</script>

<div class="stack tight">
  <p class="label" id="{id}-label">{label}</p>
  <div class="rows" role="radiogroup" aria-labelledby="{id}-label">
    <label class="row">
      <input type="radio" name={id} value="" bind:group={to} />
      <Icon name="code" />
      <span class="grow"><span>Anyone with a code</span><span class="note">{note}</span></span>
    </label>
    {#each desk.punch.devices as device (device.id)}
      <label class="row">
        <input type="radio" name={id} value={device.id} bind:group={to} />
        <Icon name={isPhone(device.platform) ? 'phone' : 'computer'} />
        <span class="grow">
          <span class="name">{visible(device.name)}</span>
          <span class="note">{system(device.platform)}{near(device.id)}</span>
        </span>
      </label>
    {/each}
  </div>
</div>
