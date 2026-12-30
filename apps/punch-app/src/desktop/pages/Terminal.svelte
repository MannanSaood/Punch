<script lang="ts">
  import { openTerminal } from '../../shared/api.ts'
  import { visible } from '../../shared/format.ts'
  import type { Device } from '../../shared/types.ts'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import { isPhone, trouble } from '../words.ts'

  const desk = useDesk()
  const near = $derived(desk.punch.devices.filter((it) => !isPhone(it.platform) && desk.reachable?.includes(it.id)))
  // Somebody may have changed it there, so also after everything that ended.
  const look = () => near.forEach((it) => void desk.look(it.id))
  $effect(() => {
    void desk.over
    look()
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
<h1 id="title" tabindex="-1">Open a terminal</h1>
<p class="lead">
  Choose a computer that allows it. The person there approves every session. It opens in a window of its own.
</p>
{#if desk.punch.devices.length}
  <ul class="rows">
    {#each desk.punch.devices as device (device.id)}
      {const [allowed, text] = $derived(about(device))}
      <li class="row">
        <Icon name={isPhone(device.platform) ? 'phone' : 'computer'} />
        <span class="grow"><span class={['name', { faint: !allowed }]}>{visible(device.name)}</span><span class="note">{text}</span></span>
        {#if allowed}
          <button class="main" aria-label="Ask {visible(device.name)} for a terminal" onclick={() => desk.run(() => openTerminal(device.id))}>Ask</button>
        {/if}
      </li>
    {/each}
  </ul>
{:else}
  <p class="lead">Terminals only work between paired devices.</p>
  <div><button class="main" onclick={() => desk.go('pair')}>Pair a device</button></div>
{/if}

<section class="stack tight">
  <h2>This computer</h2>
  {#if desk.hosted}
    <p>Somebody controls it now.</p>
    <div><button onclick={() => desk.go('watch')}>Watch</button></div>
  {:else if desk.here}
    <p class="lead">
      {desk.here.hosting
        ? 'Paired devices that you allowed may ask for a terminal here. You are asked every time.'
        : 'Nobody can ask for a terminal here.'}
      <button class="link" onclick={() => desk.go('settings')}>Change this in the settings</button>
    </p>
  {/if}
</section>
