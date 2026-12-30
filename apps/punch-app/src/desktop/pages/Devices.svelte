<script lang="ts">
  import { visible } from '../../shared/format.ts'
  import { useDesk } from '../desk.svelte.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import DeviceShape from '../DeviceShape.svelte'
  import Icon from '../Icon.svelte'
  import { system } from '../words.ts'

  const desk = useDesk()
  const allowed = (count: number) => (count ? `${count} of 4 allowed` : 'Nothing allowed')
  const near = (id: string) =>
    desk.reachable ? (desk.reachable.includes(id) ? ', reachable now' : ', not reachable now') : ''
</script>

<h1 id="title" tabindex="-1">Devices</h1>
{#if desk.punch.devices.length}
  <ul class="rows">
    {#each desk.punch.devices as device (device.id)}
      <li>
        <button class="row" onclick={() => desk.go('device', device.id)}>
          <DeviceShape {device} />
          <span class="grow">
            <span class="name">{visible(device.name)}</span>
            <span class="note">{system(device.platform)}{near(device.id)}</span>
          </span>
          <span class="note">{allowed(device.permissions.length)}</span>
          <Icon name="next" />
        </button>
      </li>
    {/each}
  </ul>
{:else}
  <div class="scene"><Shape is="square" look="soft" size={6} alive><Icon name="devices" /></Shape><p class="lead">No paired devices yet. Pair one to send without a code.</p></div>
{/if}
<div><button class="main" onclick={() => desk.go('pair')}>Pair a device</button></div>
