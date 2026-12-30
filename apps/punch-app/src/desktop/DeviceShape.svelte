<script lang="ts">
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import type { Device } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { isPhone } from './words.ts'

  // Full if it can be reached now, and a line if not. The words say it too.
  let { device, size = 2.5 }: { device: Device; size?: number } = $props()
  const desk = useDesk()
  const near = $derived(desk.reachable?.includes(device.id) ?? false)
</script>

<Shape is={formOf(device.name)} look={near ? 'full' : 'line'} alive={near} {size}><Icon name={isPhone(device.platform) ? 'phone' : 'computer'} /></Shape>
