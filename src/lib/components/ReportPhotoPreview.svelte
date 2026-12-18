<script lang="ts">
  import { X } from 'lucide-svelte';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { ClassroomPhoto } from '$lib/types';

  let {
    photo,
    studentName,
    close,
  }: {
    photo: ClassroomPhoto;
    studentName: string;
    close: () => void;
  } = $props();
  const reports = useClassroomStore().semesterReports;
  let failed = $state(false);
</script>

<div class="fixed inset-0 z-50 grid place-items-center bg-slate-950/90 p-6">
  <div
    role="dialog"
    aria-modal="true"
    aria-label="Photo preview"
    tabindex="-1"
    use:focusTrap={{ trap: true }}
    onkeydown={(event) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        event.preventDefault();
        close();
      }
    }}
    class="flex h-full min-h-0 w-full min-w-0 flex-col gap-3 text-white"
  >
    <div class="flex items-center gap-4 text-sm">
      <strong class="truncate">{studentName}</strong>
      <span class="min-w-0 flex-1 truncate text-slate-200">{photo.originalFilename}</span>
      <button
        type="button"
        class="flex items-center gap-1 rounded-lg bg-white/10 px-3 py-2 hover:bg-white/20"
        onclick={close}
      >
        <X class="size-4" aria-hidden="true" /> Close preview
      </button>
    </div>
    {#if failed}
      <p role="alert" class="m-auto">
        Couldn’t load the original photo. Check that the file is available.
      </p>
    {:else}
      <img
        class="min-h-0 w-full flex-1 object-contain"
        src={reports.resolveMediaUrl(photo.relativePath)}
        alt={photo.originalFilename}
        onerror={() => (failed = true)}
      />
    {/if}
  </div>
</div>
