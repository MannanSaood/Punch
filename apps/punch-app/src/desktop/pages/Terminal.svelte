<script lang="ts">
  import { untrack } from 'svelte'
  import { openTerminal } from '../../shared/api.ts'
  import { visible } from '../../shared/format.ts'
  import type { Device } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import Cog from '../Cog.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import DeviceShape from '../DeviceShape.svelte'
  import Icon from '../Icon.svelte'
  import { isPhone, trouble } from '../words.ts'

  const desk = useDesk()
  const size = $derived(desk.punch.devices.length < 5 ? 11.5 : 8)
  const near = $derived(desk.punch.devices.filter((it) => !isPhone(it.platform) && desk.reachable?.includes(it.id)))
  // Somebody may have changed it there, so also after everything that ended.
  const look = () => near.forEach((it) => void desk.look(it.id))
  const who = $derived(near.map((it) => it.id).join())
  $effect(() => {
    void [desk.over, who]
    untrack(look)
  })

  function about(device: Device): [allowed: boolean, text: string] {
    if (isPhone(device.platform)) return [false, 'A phone never hosts a terminal']
    if (!desk.reachable) return [false, 'Not known whether it is reachable']
    if (!desk.reachable.includes(device.id)) return [false, 'Not reachable now']
    const view = desk.views[device.id]
    if (!view) return [false, 'Asking the device']
    if (!('permissions' in view)) return [false, trouble(view)]
    return view.permissions.includes('terminal') ? [true, 'Allows you to ask'] : [false, 'Does not allow this']
  }
</script>

<svelte:window onfocus={look} />
<Back to="home" label="Home" title="Open a terminal" />
{#if desk.punch.devices.length}
  <ul class="tiles fill" style:--least="calc(var(--unit) * {size} + 2.5rem)">
    {#each desk.punch.devices as device (device.id)}
      {const [allowed, text] = $derived(about(device))}
      <li class="tile">
        {#if allowed}
          <button class="tile" aria-label="Ask {visible(device.name)} for a terminal" onclick={() => desk.run(() => openTerminal(device.id))}>
            <DeviceShape {device} {size} icon="terminal" />
            <span class="name">{visible(device.name)}</span>
            <span class="ask">Ask</span>
          </button>
        {:else}
          <DeviceShape {device} {size} dim />
          <span class="name faint">{visible(device.name)}</span><span class="note">{text}</span>
        {/if}
      </li>
    {/each}
  </ul>
{:else}
  <ul class="tiles fill">
    <li><button class="tile" onclick={() => desk.go('pair')}><Cog size={18}><Icon name="plus" /></Cog><b>Pair a device</b><span class="note">Terminals only work between paired devices</span></button></li>
  </ul>
{/if}

<div class="here">
  {#if desk.hosted?.kind === 'hosted_terminal'}<button class="warn" onclick={() => desk.go('watch')}>Somebody controls this computer. Watch</button>
  {:else if desk.here}<button class="link note" onclick={() => desk.go('settings')}>{desk.here.hosting ? 'Who may open a terminal here' : 'Nobody may open a terminal here'}</button>{/if}
</div>

<style>
  .tiles { align-content: center; }
  li.tile { padding: 0; }
  li.tile > :global(.shape) { margin-top: 0.75rem; }
  .ask { margin-top: 0.75rem; padding: 0.5rem 1.5rem; border-radius: 1.25rem; background: var(--text); color: var(--bg); font-weight: 600; }
  .here { text-align: center; }
</style>
