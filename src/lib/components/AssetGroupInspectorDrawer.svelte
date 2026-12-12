<script lang="ts">
  import {
    AlertCircle,
    AlertTriangle,
    BookOpen,
    Check,
    ChevronRight,
    FileText,
    GripVertical,
    Image,
    Layers,
    Link2,
    Printer,
    StickyNote,
    Trash2,
    Ungroup,
    X,
  } from 'lucide-svelte';
  import { useAssetImport, useAssetInspector, useVaultStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type { AssetGroup } from '$lib/types';
  import {
    formatAssetBadgeLabel,
    getOfficeFormatMeta,
    isVisualAssetKind,
  } from '$lib/utils/assetDisplay';
  import { createDragReorder } from '$lib/utils/dragReorder.svelte';
  import { focusTrap } from '$lib/utils/focusTrap';
  import { createSaveFeedback } from '$lib/utils/saveFeedback.svelte';
  import AddFilesSplitButton from './AddFilesSplitButton.svelte';
  import AssetShareActions from './AssetShareActions.svelte';
  import AssetThumbnail from './AssetThumbnail.svelte';
  import AutosaveTitle from './AutosaveTitle.svelte';
  import DeleteAssetGroupDialog from './DeleteAssetGroupDialog.svelte';
  import FileDropOverlay from './FileDropOverlay.svelte';
  import LinkExistingAssetModal from './LinkExistingAssetModal.svelte';
  import NotesEditor from './NotesEditor.svelte';
  import TagPicker from './TagPicker.svelte';
  import ThemePicker from './ThemePicker.svelte';

  interface Props {
    group: AssetGroup;
  }

  let { group }: Props = $props();

  const inspector = useAssetInspector();
  const vaultStore = useVaultStore();
  const assetImport = useAssetImport();
  const shellModals = useShellModals();

  let drawerEl = $state<HTMLDivElement | null>(null);
  let titleInputRef: AutosaveTitle | null = $state(null);
  let notesEditorRef: NotesEditor | null = $state(null);
  let addExistingModalOpen = $state(false);
  let lastGroupId = $state<string | null>(null);
  let deleteDialogOpen = $state(false);
  let confirmingUngroup = $state(false);
  let isUngrouping = $state(false);

  const saveFeedback = createSaveFeedback({
    getEntityId: () => group.id,
    getIsSaving: () => inspector.isSaving,
    getError: () => inspector.saveError,
  });

  const memberDrag = createDragReorder({
    getIds: () => group.assets.map((m) => m.id),
    onReorder: (nextIds) => inspector.reorderGroupMembers(group.id, nextIds),
  });

  // Reset transient drawer UI state when switching inspected groups
  $effect(() => {
    if (group.id !== lastGroupId) {
      lastGroupId = group.id;
      addExistingModalOpen = false;
      deleteDialogOpen = false;
      confirmingUngroup = false;
      isUngrouping = false;
      memberDrag.reset();
    }
  });

  // Auto-focus title input when opening a newly created Asset Group
  $effect(() => {
    void group.id;
    const ref = titleInputRef;
    if (ref && inspector.shouldFocusTitle) {
      if (inspector.consumeFocusTitle()) {
        queueMicrotask(() => {
          ref.focus(true);
        });
      }
    }
  });

  async function handleSaveTitle(groupId: string, nextTitle: string): Promise<string | null> {
    const updated = await inspector.updateAssetGroup({ id: groupId, title: nextTitle });
    return updated?.title ?? null;
  }

  async function handleSaveNotes(groupId: string, notesMarkdown: string) {
    await inspector.updateAssetGroup({ id: groupId, notesMarkdown });
  }

  function handleOpenNewTextAsset() {
    shellModals.openNewTextAsset({
      themeIds: [],
      tagNames: [],
      lessonId: null,
      lessonTitle: null,
      groupId: group.id,
      groupTitle: group.title,
    });
  }

  function handleClose() {
    confirmingUngroup = false;
    titleInputRef?.flush();
    notesEditorRef?.flush();
    inspector.close();
  }

  async function handleUngroup() {
    if (isUngrouping) {
      return;
    }
    titleInputRef?.cancelPending();
    notesEditorRef?.cancelPending();
    isUngrouping = true;
    try {
      await vaultStore.ungroupAssetGroup(group.id);
    } finally {
      isUngrouping = false;
      confirmingUngroup = false;
    }
  }

  async function handleConfirmDeleteGroup(deleteAssets: boolean) {
    titleInputRef?.cancelPending();
    notesEditorRef?.cancelPending();
    const ok = await vaultStore.deleteAssetGroup(group.id, deleteAssets);
    if (ok) {
      deleteDialogOpen = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (addExistingModalOpen || deleteDialogOpen || event.defaultPrevented) {
      return;
    }
    const hasOtherOpenModal = Array.from(
      document.querySelectorAll('[role="dialog"][aria-modal="true"]')
    ).some((el) => el !== drawerEl);
    if (hasOtherOpenModal) {
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      if (confirmingUngroup) {
        confirmingUngroup = false;
        return;
      }
      handleClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<FileDropOverlay
  scopeLabel={group.title}
  onDropFiles={(paths, moveOriginals) =>
    assetImport.importFiles({ groupId: group.id, sourcePaths: paths, moveOriginals })}
/>

<div
  class="lv-backdrop-enter fixed inset-0 z-40 flex justify-end bg-slate-950/35"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget) {
      handleClose();
    }
  }}
>
  <div
    bind:this={drawerEl}
    use:focusTrap={{ trap: !addExistingModalOpen && !deleteDialogOpen }}
    role="dialog"
    aria-modal="true"
    aria-label={group.title}
    data-testid="asset-group-inspector-drawer"
    class="lv-drawer-right-enter flex h-full w-full max-w-xl flex-col border-l border-slate-200 bg-white shadow-2xl"
  >
    <!-- Drawer header -->
    <header class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
      <div class="min-w-0 flex-1">
        <div class="mb-1.5 flex items-center gap-2">
          <span
            class="inline-flex items-center gap-1 rounded-md bg-indigo-50 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide tabular-nums text-indigo-800 ring-1 ring-indigo-200/80"
          >
            <Layers class="h-3 w-3" />
            <span>
              ASSET GROUP · {group.assets.length} {group.assets.length === 1 ? 'Asset' : 'Assets'}
            </span>
          </span>
          <span role="status" aria-live="polite" class="inline-flex items-center gap-1 text-[11px]">
            {#if inspector.isSaving}
              <span class="text-slate-600">Saving…</span>
            {:else if saveFeedback.showSaved}
              <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
              <span class="font-medium text-emerald-700">Saved</span>
            {/if}
          </span>
        </div>

        <AutosaveTitle
          bind:this={titleInputRef}
          documentId={group.id}
          title={group.title}
          ariaLabel="Asset Group title"
          placeholder="Untitled Asset Group"
          onSave={handleSaveTitle}
          class="w-full rounded-md border-0 bg-transparent p-0 text-lg font-bold tracking-tight text-slate-900 placeholder:text-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
        />
      </div>

      <button
        type="button"
        aria-label="Close Asset Group Inspector"
        title="Close Asset Group Inspector"
        onclick={handleClose}
        class="rounded-lg p-1.5 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </header>

    <!-- Scrollable body -->
    <div class="flex-1 space-y-6 overflow-y-auto px-5 py-5">
      {#if inspector.saveError}
        <div
          role="alert"
          class="flex items-center justify-between gap-3 rounded-xl border border-amber-200 bg-amber-50 px-3.5 py-2.5 text-xs text-amber-800"
        >
          <div class="flex items-center gap-2">
            <AlertCircle class="h-4 w-4 shrink-0 text-amber-600" />
            <span>Save failed: {inspector.saveError}</span>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <button
              type="button"
              onclick={() => void inspector.retryLastAction()}
              class="rounded-md border border-amber-300 bg-white px-2 py-0.5 font-semibold text-amber-800 transition hover:bg-amber-100"
            >
              Retry
            </button>
            <button
              type="button"
              onclick={() => inspector.clearSaveError()}
              class="font-medium text-amber-700 hover:text-amber-900"
            >
              Dismiss
            </button>
          </div>
        </div>
      {/if}

      <!-- Quick Copy, Print & Share actions -->
      <div class="flex flex-wrap items-center justify-end gap-2">
        <button
          type="button"
          data-testid="print-group-btn"
          aria-label="Print {group.title}"
          onclick={() => shellModals.openPrintBatch({ kind: 'assetGroup', groupId: group.id })}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900"
        >
          <Printer class="h-3.5 w-3.5" />
          <span>Print</span>
        </button>
        <AssetShareActions target={{ kind: 'group', group }} variant="labeled" />
      </div>

      <!-- Asset Group Notes & Instructions -->
      <section aria-labelledby="group-inspector-notes-heading">
        <div class="mb-2 flex items-center gap-2">
          <FileText class="h-4 w-4 text-slate-400" />
          <h3
            id="group-inspector-notes-heading"
            class="text-xs font-semibold uppercase tracking-wider text-slate-500"
          >
            Asset Group Notes &amp; Instructions
          </h3>
        </div>
        <NotesEditor
          bind:this={notesEditorRef}
          documentId={group.id}
          markdown={group.notesMarkdown}
          ariaLabel="Asset Group notes"
          testId="asset-group-notes-editor"
          placeholder="Add overall prep instructions, craft steps, or teaching notes for this Asset Group…"
          onSave={handleSaveNotes}
        />
      </section>

      <!-- Themes & Shared Tags -->
      <section aria-label="Themes and Tags" class="space-y-3 border-t border-slate-100 pt-4">
        <ThemePicker
          themes={vaultStore.themes}
          selectedThemeIds={group.themeIds}
          resetKey={group.id}
          onChange={async (nextThemeIds) => {
            await inspector.setGroupThemes(group.id, nextThemeIds);
          }}
        />

        <TagPicker
          selectedTags={group.tags}
          allTags={vaultStore.tags}
          onAddTag={async (name) => {
            await inspector.attachGroupTag(group.id, name);
          }}
          onRemoveTag={async (tagId) => {
            await inspector.detachGroupTag(group.id, tagId);
          }}
        />
      </section>

      <!-- Ordered Members -->
      <section aria-labelledby="group-inspector-members-heading" class="border-t border-slate-100 pt-4">
        <div class="mb-2.5 flex flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <Layers class="h-4 w-4 text-slate-400" />
            <h3
              id="group-inspector-members-heading"
              class="text-xs font-semibold uppercase tracking-wider text-slate-500"
            >
              Members
            </h3>
            <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-500">
              {group.assets.length}
            </span>
          </div>

          <div class="flex flex-wrap items-center gap-1.5">
            <button
              type="button"
              disabled={assetImport.isImporting}
              onclick={() => (addExistingModalOpen = true)}
              class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 disabled:opacity-60"
            >
              <Link2 class="h-3.5 w-3.5" />
              <span>Add Existing Assets…</span>
            </button>

            <button
              type="button"
              disabled={assetImport.isImporting}
              onclick={handleOpenNewTextAsset}
              class="inline-flex items-center gap-1.5 rounded-lg border border-amber-200 bg-amber-50/70 px-2.5 py-1.5 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-300 hover:bg-amber-50 disabled:opacity-60"
            >
              <StickyNote class="h-3.5 w-3.5 text-amber-600" />
              <span>New Text Asset</span>
            </button>

            <AddFilesSplitButton
              disabled={assetImport.isImporting}
              variant="secondary"
              onPickFiles={(moveOriginals) =>
                assetImport.pickAndImport({ groupId: group.id, moveOriginals })}
            />
          </div>
        </div>

        <p class="mb-2.5 text-xs text-slate-500">Each Asset belongs to one Asset Group.</p>

        {#if group.assets.length === 0}
          <p class="rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs text-slate-500">
            No Assets in this Asset Group yet.
          </p>
        {:else}
          <ul class="space-y-1.5" data-testid="group-inspector-members">
            {#each group.assets as member (member.id)}
              {@const memberHasNotes = member.notesMarkdown.trim().length > 0}
              {@const isVisual = isVisualAssetKind(member.kind)}
              {@const memberOfficeMeta = getOfficeFormatMeta(member)}
              {@const isExplicitCover = group.coverAssetId === member.id}
              <li
                data-testid="group-member-item-{member.id}"
                draggable={true}
                {...memberDrag.handlers(member.id)}
                class="group/member flex items-center gap-2 rounded-xl border bg-white px-2.5 py-2 transition {memberDrag.isDropTarget(
                  member.id
                )
                  ? 'border-indigo-400 ring-2 ring-indigo-300/70'
                  : 'border-slate-200/80 hover:border-indigo-300 hover:bg-indigo-50/20'} {memberDrag.isDragging(
                  member.id
                )
                  ? 'opacity-50'
                  : ''}"
              >
                <span
                  aria-hidden="true"
                  title="Drag to reorder"
                  class="shrink-0 cursor-grab text-slate-300 transition group-hover/member:text-slate-500 active:cursor-grabbing"
                >
                  <GripVertical class="h-3.5 w-3.5" />
                </span>

                <button
                  type="button"
                  aria-label="Inspect {member.title}"
                  onkeydown={(e) => memberDrag.handleKeydown(e, member.id)}
                  onclick={() => {
                    titleInputRef?.flush();
                    notesEditorRef?.flush();
                    void inspector.inspectGroupMember(member);
                  }}
                  class="flex min-w-0 flex-1 items-center gap-2.5 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1"
                >
                  <div class="h-9 w-9 shrink-0 overflow-hidden rounded-lg">
                    <AssetThumbnail
                      asset={member}
                      resolveAssetUrl={(rel) => vaultStore.resolveAssetUrl(rel)}
                      variant="tile"
                      maxWidth={96}
                    />
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-1.5">
                      <span class="truncate text-xs font-semibold text-slate-900">
                        {member.title}
                      </span>
                      <span
                        class="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase {memberOfficeMeta
                          ? memberOfficeMeta.pillClasses
                          : 'bg-slate-100 text-slate-600'}"
                      >
                        {formatAssetBadgeLabel(member)}
                      </span>
                      {#if memberHasNotes}
                        <span
                          title="Has notes"
                          aria-label="Has notes"
                          class="inline-flex items-center gap-0.5 rounded bg-amber-50 px-1 py-0.5 text-[10px] font-medium text-amber-800 ring-1 ring-amber-200/70"
                        >
                          <FileText class="h-2.5 w-2.5" />
                        </span>
                      {/if}
                      {#if member.isMissing}
                        <span
                          class="inline-flex items-center gap-0.5 rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-800"
                        >
                          <AlertTriangle class="h-2.5 w-2.5" />
                          <span>Missing</span>
                        </span>
                      {/if}
                    </div>
                  </div>
                  <ChevronRight class="h-4 w-4 shrink-0 text-slate-300 transition group-hover/member:text-slate-500" />
                </button>

                <div class="flex shrink-0 items-center gap-1">
                  {#if isVisual && !member.isMissing}
                    {#if isExplicitCover}
                      <button
                        type="button"
                        aria-label="Clear cover for {member.title}"
                        title="Current Asset Group cover — click to clear"
                        onclick={() => void inspector.setGroupCover(group.id, null)}
                        class="inline-flex items-center gap-1 rounded-md bg-emerald-50 px-2 py-1 text-[10px] font-semibold text-emerald-700 ring-1 ring-emerald-200/80 transition hover:bg-emerald-100"
                      >
                        <Check class="h-3 w-3" />
                        <span>Cover</span>
                      </button>
                    {:else}
                      <button
                        type="button"
                        aria-label="Set {member.title} as cover"
                        title="Set as Asset Group cover"
                        onclick={() => void inspector.setGroupCover(group.id, member.id)}
                        class="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-[10px] font-medium text-slate-600 transition hover:border-indigo-300 hover:bg-indigo-50 hover:text-indigo-700"
                      >
                        <Image class="h-3 w-3" />
                        <span>Set cover</span>
                      </button>
                    {/if}
                  {/if}

                  <button
                    type="button"
                    aria-label="Remove {member.title} from Asset Group"
                    title="Remove from Asset Group"
                    onclick={() => void inspector.removeMemberFromGroup(group.id, member.id)}
                    class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
                  >
                    <X class="h-3.5 w-3.5" />
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <!-- Used in Lessons -->
      <section aria-labelledby="group-inspector-lessons-heading" class="border-t border-slate-100 pt-4">
        <div class="mb-2.5 flex items-center gap-2">
          <BookOpen class="h-4 w-4 text-slate-400" />
          <h3
            id="group-inspector-lessons-heading"
            class="text-xs font-semibold uppercase tracking-wider text-slate-500"
          >
            Used in Lessons
          </h3>
          {#if inspector.groupLessons.length > 0}
            <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-500">
              {inspector.groupLessons.length}
            </span>
          {/if}
        </div>

        {#if inspector.isLoadingGroupLessons}
          <p class="text-xs text-slate-600">Loading linked Lessons…</p>
        {:else if inspector.groupLessons.length === 0}
          <p class="rounded-xl border border-slate-100 bg-slate-50/70 px-3.5 py-2.5 text-xs text-slate-500">
            Not used in any Lessons yet.
          </p>
        {:else}
          <ul class="space-y-1.5">
            {#each inspector.groupLessons as lesson (lesson.id)}
              <li>
                <button
                  type="button"
                  onclick={() => void inspector.jumpToLesson(lesson.id)}
                  class="flex w-full items-center justify-between gap-2 rounded-xl border border-slate-200/80 bg-white px-3.5 py-2 text-left text-xs font-medium text-slate-800 transition hover:border-slate-300 hover:bg-slate-50"
                >
                  <span class="flex min-w-0 items-center gap-2">
                    <BookOpen class="h-3.5 w-3.5 shrink-0 text-slate-400" />
                    <span class="truncate">{lesson.title}</span>
                  </span>
                  <span class="shrink-0 text-[11px] text-slate-600">Open →</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    </div>

    <!-- Inline Ungroup confirmation -->
    {#if confirmingUngroup}
      <div
        data-testid="ungroup-confirm-bar"
        role="region"
        aria-label="Confirm Ungroup"
        class="border-t border-amber-200 bg-amber-50/90 px-5 py-3"
      >
        <p class="text-xs leading-relaxed text-amber-950">
          Ungroup this Asset Group? Title, notes, and member order will be removed; all
          {group.assets.length}
          {group.assets.length === 1 ? 'Asset stays' : 'Assets stay'} in your Vault.
        </p>
        <div class="mt-2.5 flex items-center justify-end gap-2">
          <button
            type="button"
            disabled={isUngrouping}
            onclick={() => (confirmingUngroup = false)}
            class="rounded-lg border border-amber-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={isUngrouping}
            onclick={() => void handleUngroup()}
            class="inline-flex items-center gap-1.5 rounded-lg bg-amber-700 px-2.5 py-1 text-xs font-semibold text-white shadow-2xs transition hover:bg-amber-800 disabled:opacity-50"
          >
            <Ungroup class="h-3.5 w-3.5" />
            <span>{isUngrouping ? 'Ungrouping…' : 'Confirm Ungroup'}</span>
          </button>
        </div>
      </div>
    {/if}

    <!-- Drawer footer -->
    <footer class="flex items-center justify-between gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
      <div class="flex items-center gap-1.5">
        <button
          type="button"
          disabled={isUngrouping}
          aria-expanded={confirmingUngroup}
          onclick={() => (confirmingUngroup = !confirmingUngroup)}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-100 hover:text-slate-900 disabled:opacity-50"
        >
          <Ungroup class="h-3.5 w-3.5" />
          <span>{isUngrouping ? 'Ungrouping…' : 'Ungroup'}</span>
        </button>

        <button
          type="button"
          onclick={() => (deleteDialogOpen = true)}
          class="inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-50 hover:text-rose-700"
        >
          <Trash2 class="h-3.5 w-3.5" />
          <span>Delete Asset Group</span>
        </button>
      </div>

      <button
        type="button"
        onclick={handleClose}
        class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
      >
        Done
      </button>
    </footer>
  </div>
</div>

{#if addExistingModalOpen}
  <LinkExistingAssetModal
    themes={vaultStore.themes}
    defaultThemeId={group.themeIds[0] ?? null}
    linkedAssetIds={[]}
    includeGroups={false}
    title="Add Existing Assets"
    confirmVerb="Add"
    submittingLabel="Adding…"
    selectionHint="Select one or more standalone Assets to add to this Asset Group"
    resolveAssetUrl={(relativePath) => vaultStore.resolveAssetUrl(relativePath)}
    onQueryPicker={(input) => vaultStore.queryAssetPicker(input)}
    onConfirm={async ({ assetIds }) => {
      const updated = await vaultStore.addAssetsToGroup(group.id, assetIds);
      return updated !== null;
    }}
    onClose={() => (addExistingModalOpen = false)}
  />
{/if}

{#if deleteDialogOpen}
  <DeleteAssetGroupDialog
    {group}
    affectedLessons={inspector.groupLessons}
    isLoadingLessons={inspector.isLoadingGroupLessons}
    onUngroupAndKeep={() => handleConfirmDeleteGroup(false)}
    onDeleteGroupAndAssets={() => handleConfirmDeleteGroup(true)}
    onClose={() => (deleteDialogOpen = false)}
  />
{/if}
