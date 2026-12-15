<script lang="ts">
  import type { ThumbnailBucket } from '$lib/adapter/desktopShell';
  import { useImageThumbnailCache } from '$lib/context/appContext';
  import { createClassroomPhotoThumbnailLoader } from '$lib/images/imageThumbnailLoader.svelte';
  import { observeViewport } from '$lib/utils/viewportObserver';

  interface Props {
    relativePath: string | null | undefined;
    fallbackUrl: string;
    alt: string;
    bucket?: ThumbnailBucket;
    eager?: boolean;
    imgClass?: string;
    imgStyle?: string;
    containerClass?: string;
  }

  let {
    relativePath,
    fallbackUrl,
    alt,
    bucket = 'thumbnail',
    eager = false,
    imgClass = 'h-full w-full object-cover',
    imgStyle,
    containerClass = 'h-full w-full',
  }: Props = $props();

  const imageThumbnails = useImageThumbnailCache();

  let containerEl = $state<HTMLDivElement | null>(null);
  let hasEnteredViewport = $state(false);

  const thumb = createClassroomPhotoThumbnailLoader(
    imageThumbnails,
    () => bucket,
    () => (relativePath && fallbackUrl ? { relativePath, fallbackUrl } : null),
    () => eager || hasEnteredViewport
  );

  $effect(() => {
    if (eager || hasEnteredViewport) {
      return;
    }
    const el = containerEl;
    if (!el) {
      return;
    }
    return observeViewport(
      el,
      (visible) => {
        if (visible) {
          hasEnteredViewport = true;
        }
      },
      '600px 0px'
    );
  });
</script>

<div bind:this={containerEl} class={containerClass}>
  {#if thumb.url}
    <img
      src={thumb.url}
      {alt}
      decoding="async"
      draggable="false"
      style={imgStyle}
      onerror={() => thumb.markImageError()}
      class={imgClass}
    />
  {/if}
</div>
