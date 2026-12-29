<script lang="ts">
  import { size, visible } from '../shared/format.ts'
  import type { FileInfo } from '../shared/types.ts'
  import Icon from './Icon.svelte'
  import Name from './Name.svelte'

  let { file, remove }: { file: FileInfo; remove?: () => unknown } = $props()
</script>

<li class="row">
  <Icon name="file" />
  <div class="grow">
    <Name text={file.name} file />
    <span class="note">{size(file.size)}{#if file.risk === 'high' || file.disguised}, <b class="warn">high risk</b>{/if}</span>
    {#if file.fingerprint}<span class="note">File fingerprint: {file.fingerprint}</span>{/if}
  </div>
  {#if remove}<button class="square" aria-label="Remove {visible(file.name)}" onclick={remove}><Icon name="close" /></button>{/if}
</li>
