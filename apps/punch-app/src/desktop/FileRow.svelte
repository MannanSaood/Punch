<script lang="ts">
  import { size, visible } from '../shared/format.ts'
  import type { FileInfo } from '../shared/types.ts'
  import Icon from './Icon.svelte'
  import Name from './Name.svelte'

  import { inside } from './words.ts'

  let { file, remove }: { file: FileInfo; remove?: () => unknown } = $props()
</script>

<li class="row">
  {#if file.folder}<Icon name="folder" />{/if}
  <div class="grow">
    <Name text={file.name} file={!file.folder} />
    <span class="note">{file.folder ? `${inside(file.folder)}, ` : ''}{size(file.size)}{#if file.risk === 'high' || file.disguised}, <b class="warn">high risk</b>{/if}</span>
  </div>
  {#if remove}<button class="square" aria-label="Remove {visible(file.name)}" onclick={remove}><Icon name="close" /></button>{/if}
</li>
