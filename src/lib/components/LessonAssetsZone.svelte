<script lang="ts">
  import {
    AlertTriangle,
    ChevronDown,
    ChevronRight,
    ExternalLink,
    FileText,
    FolderOpen,
    Image,
    Layers,
    Link2,
    StickyNote,
    Unlink,
    Upload,
  } from 'lucide-svelte';
  import {
    useAssetImport,
    useAssetInspector,
    useVaultStore,
  } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type { Asset, LessonDetail } from '$lib/types';
  import { notesExcerpt } from '$lib/utils/assetDisplay';
  import { formatBytes } from '$lib/utils/format';
  import AddFilesSplitButton from './AddFilesSplitButton.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import LinkExistingAssetModal from './LinkExistingAssetModal.svelte';

  interface Props {
    lesson: LessonDetail;
  }

  let { lesson }: Props = $props();

  const vaultStore = useVaultStore();
  const assetImport = useAssetImport();
  const inspector = useAssetInspector();
  const shellModals = useShellModals();

  const coverAssetId = $derived(lesson.coverAsset?.id ?? null);

  let unlinkingAssetId = $state<string | null>(null);
  let unlinkingGroupId = $state<string | null>(null);
  let settingCoverAssetId = $state<string | null>(null);
  let expandedGroupIds = $state<Record<string, boolean>>({});
  let linkModalOpen = $state(false);
  let lastLessonId = $state<string | null>(null);

  // Close link modal and reset expanded group state when navigating to a different Lesson
  $effect(() => {
    if (lesson.id !== lastLessonId) {
      lastLessonId = lesson.id;
      linkModalOpen = false;
      expandedGroupIds = {};
    }
  });

  function isVisualAsset(asset: Asset): boolean {
    return asset.kind === 'image' || asset.kind === 'pdf';
  }

  function toggleGroupExpand(groupId: string) {
    expandedGroupIds = {
      ...expandedGroupIds,
      [groupId]: !expandedGroupIds[groupId],
    };
  }

  async function handleSetCover(assetId: string) {
    settingCoverAssetId = assetId;
    try {
      await vaultStore.setLessonCoverAsset(lesson.id, assetId);
    } finally {
      settingCoverAssetId = null;
    }
  }

  async function handleUnlink(assetId: string) {
    unlinkingAssetId = assetId;
    try {
      await vaultStore.unlinkAssetFromLesson(lesson.id, assetId);
    } finally {
      unlinkingAssetId = null;
    }
  }

  async function handleUnlinkGroup(groupId: string) {
    unlinkingGroupId = groupId;
    try {
      await vaultStore.unlinkAssetGroupFromLesson(lesson.id, groupId);
    } finally {
      unlinkingGroupId = null;
    }
  }

  function handleOpenNewTextAsset() {
    shellModals.openNewTextAsset({
      themeIds: [...lesson.themeIds],
      tagNames: [],
      lessonId: lesson.id,
      lessonTitle: lesson.title,
    });
  }
</script>

<div class="space-y-4">
  <!-- Drop zone + native file picker -->
  <div
    data-testid="asset-drop-zone"
    class="flex flex-col items-center justify-between gap-3 rounded-xl border-2 border-dashed border-slate-200 bg-slate-50/60 px-5 py-5 transition hover:border-slate-300 sm:flex-row"
  >
    <div class="flex items-center gap-3 text-left">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-white text-slate-500 ring-1 ring-slate-200"
      >
        <Upload class="h-4 w-4" />
      </div>
      <div>
        <p class="text-sm font-medium text-slate-800">
          {#if assetImport.isImporting}
            Importing files into Vault…
          {:else}
            Drop worksheets, images, PDFs, or audio clips here
          {/if}
        </p>
        <p class="text-xs text-slate-500">
          Copies into your Vault by default. Hold ⌘ while dropping or clicking to move originals to
          macOS Trash.
        </p>
      </div>
    </div>

    <div class="flex shrink-0 flex-wrap items-center gap-2">
      <button
        type="button"
        disabled={assetImport.isImporting}
        onclick={() => (linkModalOpen = true)}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 shadow-xs transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 disabled:opacity-60"
      >
        <Link2 class="h-3.5 w-3.5" />
        <span>Link Existing Asset…</span>
      </button>

      <button
        type="button"
        onclick={handleOpenNewTextAsset}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-amber-200 bg-amber-50/70 px-3 py-2 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-300 hover:bg-amber-50"
      >
        <StickyNote class="h-3.5 w-3.5 text-amber-600" />
        <span>New Text Asset</span>
      </button>

      <AddFilesSplitButton
        disabled={assetImport.isImporting}
        variant="secondary"
        onPickFiles={(moveOriginals) =>
          assetImport.pickAndImport({ lessonId: lesson.id, moveOriginals })}
      />
    </div>
  </div>

  {#if !inspector.group}
    <FileDropOverlay
      scopeLabel="this Lesson"
      onDropFiles={(paths, moveOriginals) =>
        assetImport.importFiles({ lessonId: lesson.id, sourcePaths: paths, moveOriginals })}
    />
  {/if}

  <!-- Linked Asset Groups (collapsed by default with inline member expansion) -->
  {#if lesson.assetGroups.length > 0}
    <ul class="space-y-2.5" data-testid="lesson-asset-groups">
      {#each lesson.assetGroups as group (group.id)}
        {@const isExpanded = Boolean(expandedGroupIds[group.id])}
        {@const groupHasNotes = group.notesMarkdown.trim().length > 0}
        {@const groupHasActiveCover =
          coverAssetId !== null && group.assets.some((m) => m.id === coverAssetId && !m.isMissing)}
        <li
          data-testid="lesson-asset-group-{group.id}"
          class="overflow-hidden rounded-xl border bg-white shadow-2xs transition {group.hasMissingFiles
            ? 'border-amber-200 bg-amber-50/20'
            : 'border-indigo-200/80 hover:border-indigo-300'}"
        >
          <div class="flex items-center justify-between gap-3 px-3.5 py-3">
            <div class="flex min-w-0 flex-1 items-center gap-2.5">
              <button
                type="button"
                aria-expanded={isExpanded}
                aria-label={isExpanded ? `Collapse ${group.title}` : `Expand ${group.title}`}
                onclick={() => toggleGroupExpand(group.id)}
                class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg text-slate-500 transition hover:bg-indigo-50 hover:text-indigo-700"
              >
                {#if isExpanded}
                  <ChevronDown class="h-4 w-4" />
                {:else}
                  <ChevronRight class="h-4 w-4" />
                {/if}
              </button>

              <button
                type="button"
                aria-label="Inspect {group.title}"
                onclick={() => void inspector.openGroup(group)}
                class="flex min-w-0 flex-1 items-center gap-3 text-left focus:outline-none"
              >
                <div
                  class="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-indigo-50 text-indigo-600 ring-1 ring-indigo-200/70"
                >
                  {#if group.coverAsset}
                    <AssetThumbnail
                      asset={group.coverAsset}
                      resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
                      variant="tile"
                      maxWidth={160}
                    />
                  {:else}
                    <Layers class="h-5 w-5" />
                  {/if}
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span
                      class="inline-flex shrink-0 items-center gap-1 rounded bg-indigo-50 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide text-indigo-700 ring-1 ring-indigo-200/70"
                    >
                      <Layers class="h-2.5 w-2.5" />
                      <span>GROUP</span>
                    </span>
                    <span class="truncate text-sm font-semibold text-slate-900" title={group.title}>
                      {group.title}
                    </span>
                    <span class="text-xs text-slate-500">
                      · {group.assets.length} {group.assets.length === 1 ? 'item' : 'items'}
                    </span>
                    {#if groupHasNotes}
                      <span
                        title="Has group notes"
                        aria-label="Has notes"
                        class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                      >
                        <FileText class="h-2.5 w-2.5" />
                        <span>Notes</span>
                      </span>
                    {/if}
                    {#if groupHasActiveCover}
                      <span
                        class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
                      >
                        Cover
                      </span>
                    {/if}
                    {#if group.hasMissingFiles}
                      <span
                        class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-medium text-amber-800"
                      >
                        <AlertTriangle class="h-3 w-3 shrink-0" />
                        <span>Missing file</span>
                      </span>
                    {/if}
                  </div>
                </div>
              </button>
            </div>

            <div class="flex shrink-0 items-center gap-1">
              <button
                type="button"
                disabled={unlinkingGroupId === group.id}
                aria-label="Unlink {group.title} from Lesson"
                title="Unlink Asset Group from Lesson"
                onclick={() => void handleUnlinkGroup(group.id)}
                class="rounded-lg p-1.5 text-slate-400 transition hover:bg-amber-50 hover:text-amber-700 disabled:opacity-40"
              >
                <Unlink class="h-4 w-4" />
              </button>
            </div>
          </div>

          {#if isExpanded}
            <div class="border-t border-slate-100 bg-slate-50/60 px-4 py-2.5 pl-12">
              {#if group.assets.length === 0}
                <p class="py-1 text-xs text-slate-500">No Assets in this group yet.</p>
              {:else}
                <ul
                  class="divide-y divide-slate-200/60"
                  data-testid="lesson-asset-group-members-{group.id}"
                >
                  {#each group.assets as member (member.id)}
                    {@const memberName = member.title || member.filename || 'Asset'}
                    {@const memberHasNotes = member.notesMarkdown.trim().length > 0}
                    {@const isMemberCover = coverAssetId === member.id}
                    {@const canSetMemberCover =
                      isVisualAsset(member) && !member.isMissing && !isMemberCover}
                    <li
                      data-testid="lesson-group-member-{member.id}"
                      class="flex items-center justify-between gap-3 py-2 first:pt-0.5 last:pb-0.5"
                    >
                      <button
                        type="button"
                        aria-label="Preview {memberName}"
                        onclick={() => void inspector.open(member)}
                        class="flex min-w-0 flex-1 items-center gap-2.5 text-left focus:outline-none"
                      >
                        <div class="h-9 w-9 shrink-0 overflow-hidden rounded-lg">
                          <AssetThumbnail
                            asset={member}
                            resolveAssetUrl={(relativePath) =>
                              vaultStore.resolveAssetUrl(relativePath)}
                            variant="tile"
                            maxWidth={120}
                          />
                        </div>
                        <div class="min-w-0 flex-1">
                          <div class="flex flex-wrap items-center gap-1.5">
                            <span
                              class="truncate text-xs font-medium text-slate-900"
                              title={memberName}
                            >
                              {memberName}
                            </span>
                            {#if member.kind !== 'text' && memberHasNotes}
                              <span
                                title="Has notes"
                                aria-label="Has notes"
                                class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                              >
                                <FileText class="h-2.5 w-2.5" />
                                <span>Notes</span>
                              </span>
                            {/if}
                            {#if isMemberCover && !member.isMissing}
                              <span
                                class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
                              >
                                Cover
                              </span>
                            {/if}
                            {#if member.isMissing}
                              <span
                                class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-800"
                              >
                                <AlertTriangle class="h-2.5 w-2.5 shrink-0" />
                                <span>Missing file</span>
                              </span>
                            {/if}
                          </div>
                          <div class="mt-0.5 text-[11px] text-slate-500">
                            {#if member.kind === 'text'}
                              <span>Activity note</span>
                            {:else}
                              <span>{formatBytes(member.sizeBytes)}</span>
                            {/if}
                          </div>
                        </div>
                      </button>

                      <div class="flex shrink-0 items-center gap-1">
                        {#if canSetMemberCover}
                          <button
                            type="button"
                            disabled={settingCoverAssetId === member.id}
                            aria-label="Set {memberName} as Cover"
                            title="Set as Cover"
                            onclick={() => void handleSetCover(member.id)}
                            class="rounded-lg p-1.5 text-slate-500 transition hover:bg-emerald-50 hover:text-emerald-700 disabled:opacity-40"
                          >
                            <Image class="h-3.5 w-3.5" />
                          </button>
                        {/if}
                        {#if member.kind !== 'text'}
                          <button
                            type="button"
                            disabled={member.isMissing || !member.relativePath}
                            aria-label="Open {memberName} in Default App"
                            title={member.isMissing
                              ? 'File is missing from disk'
                              : 'Open in Default App'}
                            onclick={() => void vaultStore.openAssetInDefaultApp(member.id)}
                            class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
                          >
                            <ExternalLink class="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            disabled={member.isMissing || !member.relativePath}
                            aria-label="Reveal {memberName} in Finder"
                            title={member.isMissing
                              ? 'File is missing from disk'
                              : 'Reveal in Finder'}
                            onclick={() => void vaultStore.revealAssetInFinder(member.id)}
                            class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-200/70 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
                          >
                            <FolderOpen class="h-3.5 w-3.5" />
                          </button>
                        {/if}
                      </div>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <!-- Asset tiles grid -->
  {#if lesson.assets.length > 0}
    <ul class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      {#each lesson.assets as asset (asset.id)}
        {@const displayName = asset.title || asset.filename || 'Asset'}
        {@const hasNotes = asset.notesMarkdown.trim().length > 0}
        {@const isCurrentCover = coverAssetId === asset.id}
        {@const canSetAsCover = isVisualAsset(asset) && !asset.isMissing && !isCurrentCover}
        <li
          data-testid="asset-tile-{asset.id}"
          class="flex items-start justify-between gap-3 rounded-xl border bg-white p-3.5 shadow-2xs transition {asset.isMissing
            ? 'border-amber-200 bg-amber-50/30'
            : asset.kind === 'text'
              ? 'border-amber-200/70 bg-amber-50/20 hover:border-amber-300'
              : 'border-slate-200/90 hover:border-slate-300'}"
        >
          <button
            type="button"
            aria-label="Preview {displayName}"
            onclick={() => void inspector.open(asset)}
            class="flex min-w-0 flex-1 items-start gap-3 text-left focus:outline-none"
          >
            <div class="h-12 w-12 shrink-0 overflow-hidden rounded-lg">
              <AssetThumbnail
                {asset}
                resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
                variant="tile"
                maxWidth={200}
              />
            </div>

            <div class="min-w-0 flex-1">
              <p class="truncate text-sm font-medium text-slate-900" title={displayName}>
                {displayName}
              </p>
              {#if asset.kind === 'text' && hasNotes}
                <p class="mt-0.5 line-clamp-2 text-xs text-slate-600">
                  {notesExcerpt(asset.notesMarkdown, 90)}
                </p>
              {/if}
              <div class="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-slate-500">
                {#if asset.kind === 'text'}
                  <span class="font-medium text-amber-800">Activity note</span>
                {:else}
                  <span>{formatBytes(asset.sizeBytes)}</span>
                {/if}
                {#if asset.kind !== 'text' && hasNotes}
                  <span
                    title="Has notes"
                    aria-label="Has notes"
                    class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1.5 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                  >
                    <FileText class="h-2.5 w-2.5" />
                    <span>Notes</span>
                  </span>
                {/if}
                {#if isCurrentCover && !asset.isMissing}
                  <span
                    class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 ring-1 ring-emerald-200/70"
                  >
                    Cover
                  </span>
                {/if}
                {#if asset.isMissing}
                  <span
                    class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-medium text-amber-800"
                  >
                    <AlertTriangle class="h-3 w-3 shrink-0" />
                    <span>Missing file</span>
                  </span>
                {/if}
              </div>
            </div>
          </button>

          <div class="flex shrink-0 items-center gap-1">
            {#if canSetAsCover}
              <button
                type="button"
                disabled={settingCoverAssetId === asset.id}
                aria-label="Set {displayName} as Cover"
                title="Set as Cover"
                onclick={() => void handleSetCover(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-emerald-50 hover:text-emerald-700 disabled:opacity-40"
              >
                <Image class="h-4 w-4" />
              </button>
            {/if}
            {#if asset.kind !== 'text'}
              <button
                type="button"
                disabled={asset.isMissing || !asset.relativePath}
                aria-label="Open {displayName} in Default App"
                title={asset.isMissing ? 'File is missing from disk' : 'Open in Default App'}
                onclick={() => void vaultStore.openAssetInDefaultApp(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <ExternalLink class="h-4 w-4" />
              </button>
              <button
                type="button"
                disabled={asset.isMissing || !asset.relativePath}
                aria-label="Reveal {displayName} in Finder"
                title={asset.isMissing ? 'File is missing from disk' : 'Reveal in Finder'}
                onclick={() => void vaultStore.revealAssetInFinder(asset.id)}
                class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 disabled:cursor-not-allowed disabled:opacity-40"
              >
                <FolderOpen class="h-4 w-4" />
              </button>
            {/if}
            <button
              type="button"
              disabled={unlinkingAssetId === asset.id}
              aria-label="Unlink {displayName} from Lesson"
              title="Unlink from Lesson"
              onclick={() => void handleUnlink(asset.id)}
              class="rounded-lg p-1.5 text-slate-400 transition hover:bg-amber-50 hover:text-amber-700 disabled:opacity-40"
            >
              <Unlink class="h-4 w-4" />
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>
{#if linkModalOpen}
  <LinkExistingAssetModal
    themes={vaultStore.themes}
    defaultThemeId={lesson.themeIds[0] ?? null}
    linkedAssetIds={lesson.assets.map((asset) => asset.id)}
    linkedGroupIds={lesson.assetGroups.map((group) => group.id)}
    resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
    onListLibraryItems={(options) => vaultStore.listAssetLibraryItemsForPicker(options)}
    onListScopedAssetTags={(filter) => vaultStore.listScopedAssetTagsForPicker(filter)}
    onConfirm={async (assetIds, groupIds) => {
      const updated = await vaultStore.linkLibraryItemsToLesson(lesson.id, assetIds, groupIds);
      return updated !== null;
    }}
    onClose={() => (linkModalOpen = false)}
  />
{/if}
