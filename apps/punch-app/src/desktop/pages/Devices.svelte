<script lang="ts">
  import { openTv } from '../../shared/api.ts'
  import { visible } from '../../shared/format.ts'
  import Cog from '../Cog.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import DeviceShape from '../DeviceShape.svelte'
  import Icon from '../Icon.svelte'
  import { canCast } from '../tv/can.ts'

  const desk = useDesk()
  const all = $derived(desk.punch.devices)
  // The fewer there are, the larger they can be.
  const size = $derived(all.length < 4 ? 11.5 : all.length < 9 ? 9 : 7)
  const near = (id: string) =>
    desk.reachable && !desk.reachable.includes(id) ? 'Not reachable now' : ''
</script>

<div class="top">
  <h1 id="title" tabindex="-1">Devices</h1>
  {#if canCast()}<button onclick={() => desk.run(openTv)}><Icon name="cast" />Show on a TV</button>{/if}
</div>
{#if !all.length}<p class="lead">No paired devices yet. Pair one to send without a code.</p>{/if}
<ul class="tiles fill" style:--least="calc(var(--unit) * {size} + 2.5rem)">
  {#each all as device (device.id)}
    <li>
      <button class="tile" onclick={() => desk.go('device', device.id)}>
        <DeviceShape {device} {size} />
        <span class="name">{visible(device.name)}</span>
        <span class="note">{near(device.id)}</span>
      </button>
    </li>
  {/each}
  <li>
    <button class="tile" onclick={() => desk.go('pair')}>
      <Cog size={all.length ? size : 18}><Icon name="plus" /></Cog>
      <b>Pair a device</b>
    </button>
  </li>
</ul>

<style>
  .top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 0.5rem 1rem; }
  .tiles { align-content: center; }
</style>
