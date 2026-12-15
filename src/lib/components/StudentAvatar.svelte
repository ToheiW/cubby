<script lang="ts">
  import { useClassroomStore, useImageThumbnailCache } from '$lib/context/appContext';
  import { createClassroomAvatarThumbnailLoader } from '$lib/images/imageThumbnailLoader.svelte';
  import type { Student } from '$lib/types';
  import { getClassroomColorOption, getStudentInitials } from '$lib/types/classroomCatalog';

  interface Props {
    student: Student;
    size?: 'sm' | 'md' | 'lg';
  }

  let { student, size = 'md' }: Props = $props();

  const classroom = useClassroomStore();
  const imageThumbnails = useImageThumbnailCache();

  let imageFailed = $state(false);
  let lastAvatarPath = $state<string | null>(null);

  const avatarUrl = $derived(classroom.resolveStudentAvatarUrl(student));
  const avatarThumb = createClassroomAvatarThumbnailLoader(
    imageThumbnails,
    'thumbnail',
    () =>
      student.avatarRelativePath && avatarUrl
        ? { relativePath: student.avatarRelativePath, fallbackUrl: avatarUrl }
        : null
  );
  const colorOption = $derived(getClassroomColorOption(student.avatarColor));
  const initials = $derived(getStudentInitials(student.fullName, student.shortName));

  const sizeClass = $derived(
    size === 'lg'
      ? 'h-14 w-14 text-base'
      : size === 'sm'
        ? 'h-7 w-7 text-[11px]'
        : 'h-9 w-9 text-xs'
  );

  $effect(() => {
    const nextPath = student.avatarRelativePath ?? null;
    if (nextPath !== lastAvatarPath) {
      lastAvatarPath = nextPath;
      imageFailed = false;
    }
  });
</script>

{#if avatarThumb.url && !imageFailed}
  <img
    src={avatarThumb.url}
    alt="{student.fullName} avatar"
    decoding="async"
    onerror={() => {
      if (avatarThumb.isThumbnail) {
        avatarThumb.markImageError();
      } else {
        imageFailed = true;
      }
    }}
    class="{sizeClass} shrink-0 rounded-full object-cover ring-1 ring-slate-900/10"
  />
{:else}
  <span
    aria-hidden="true"
    class="{sizeClass} {colorOption.avatarBgClass} {colorOption.avatarTextClass} inline-flex shrink-0 items-center justify-center rounded-full font-semibold tracking-tight ring-1 ring-slate-900/5"
  >
    {initials}
  </span>
{/if}
