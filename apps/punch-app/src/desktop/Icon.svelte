<script lang="ts">
  import { icons, type IconName } from './icons.ts'
  let { name }: { name: IconName } = $props()
</script>

<svg class="icon" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={icons[name]} />
</svg>
