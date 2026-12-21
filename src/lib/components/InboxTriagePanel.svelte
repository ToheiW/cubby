<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ExternalLink,
    Folder,
    FolderInput,
    RefreshCw,
    Send,
    Trash2,
  } from 'lucide-svelte';
  import { useAssetReplacement, useInboxStore, useVaultStore } from '$lib/context/appContext';
  import type { Asset, InboxItem } from '$lib/types';
  import {
    buildDuplicateLocationSummary,
    getPrimaryDuplicateMatch,
    isGroupConflictForTarget,
  } from '$lib/utils/duplicateDetection';
  import InboxClassificationFields, {
    NEW_GROUP_SENTINEL,
  } from './InboxClassificationFields.svelte';
  import ReplaceExistingAssetPickerModal from './ReplaceExistingAssetPickerModal.svelte';

  interface Props {
    item: InboxItem;
  }

  let { item }: Props = $props();

  const vaultStore = useVaultStore();
  const inbox = useInboxStore();
  const replacement = useAssetReplacement();

  let title = $state('');
  let notesMarkdown = $state('');
  let selectedThemeIds = $state<string[]>([]);
  let selectedTagNames = $state<string[]>([]);
  let selectedLessonId = $state('');
  let selectedGroupChoice = $state('');
  let newGroupTitle = $state('');
  let replacePickerOpen = $state(false);

  let lastItemPath = $state<string | null>(null);
  let lastVaultGeneration = $state<number>(-1);

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);
  const existingGroupId = $derived(isAddingToExistingGroup ? selectedGroupChoice : null);
  const trimmedNewGroupTitle = $derived(isCreatingNewGroup ? newGroupTitle.trim() : '');

  const primaryDuplicate = $derived(getPrimaryDuplicateMatch(item.duplicateMatches));
  const themesById = $derived.by(() => {
    const map = new Map<string, string>();
    for (const theme of vaultStore.themes) {
      map.set(theme.id, theme.name);
    }
    return map;
  });
  const duplicateSummary = $derived(
    primaryDuplicate ? buildDuplicateLocationSummary(primaryDuplicate, themesById) : null
  );
  const hasGroupConflict = $derived(
    primaryDuplicate
      ? isCreatingNewGroup
        ? Boolean(primaryDuplicate.groupId)
        : isGroupConflictForTarget(primaryDuplicate, existingGroupId)
      : false
  );
  const missingNewGroupTitle = $derived(isCreatingNewGroup && trimmedNewGroupTitle.length === 0);

  const canFile = $derived.by(() => {
    if (inbox.isTriaging) {
      return false;
    }
    if (isCreatingNewGroup) {
      return trimmedNewGroupTitle.length > 0;
    }
    if (existingGroupId !== null) {
      return true;
    }
    return (
      selectedThemeIds.length > 0 ||
      selectedTagNames.length > 0 ||
      selectedLessonId !== ''
    );
  });

  // Reset form fields when active Inbox item or Vault changes
  $effect(() => {
    const currentPath = item.relativePath;
    const currentGen = vaultStore.vaultGeneration;
    if (currentPath === lastItemPath && currentGen === lastVaultGeneration) {
      return;
    }

    lastItemPath = currentPath;
    lastVaultGeneration = currentGen;

    title = item.titleSuggestion;
    notesMarkdown = '';
    selectedLessonId = '';
    selectedGroupChoice = '';
    newGroupTitle = '';
    replacePickerOpen = false;

    if (inbox.keepSelectionForNext) {
      const validThemeIds = new Set(vaultStore.themes.map((t) => t.id));
      selectedThemeIds = inbox.stickyThemeIds.filter((id) => validThemeIds.has(id));
      selectedTagNames = [...inbox.stickyTagNames];
    } else {
      selectedThemeIds = [];
      selectedTagNames = [];
    }
  });

  function handleSelectionChange(themeIds: string[], tagNames: string[]) {
    if (inbox.keepSelectionForNext) {
      inbox.saveStickySelection(themeIds, tagNames);
    }
  }

  function handleKeepSelectionToggle(event: Event) {
    const checked = (event.currentTarget as HTMLInputElement).checked;
    inbox.setKeepSelectionForNext(checked);
    if (checked) {
      inbox.saveStickySelection(selectedThemeIds, selectedTagNames);
    }
  }

  async function handleFileAndNext() {
    if (!canFile) {
      return;
    }
    if (inbox.keepSelectionForNext && !isAddingToExistingGroup) {
      inbox.saveStickySelection(selectedThemeIds, selectedTagNames);
    }

    const trimmedTitle = title.trim();
    await inbox.fileItems({
      relativePaths: [item.relativePath],
      title: trimmedTitle.length > 0 ? trimmedTitle : undefined,
      notesMarkdown: notesMarkdown.length > 0 ? notesMarkdown : undefined,
      themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
      tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
      lessonId: selectedLessonId || undefined,
      groupId: existingGroupId ?? undefined,
      createGroupTitle: isCreatingNewGroup ? trimmedNewGroupTitle : undefined,
      allowUnassigned: false,
    });
  }

  async function handleMoveToUnassigned() {
    if (inbox.isTriaging) {
      return;
    }
    const trimmedTitle = title.trim();
    await inbox.fileItems({
      relativePaths: [item.relativePath],
      title: trimmedTitle.length > 0 ? trimmedTitle : undefined,
      notesMarkdown: notesMarkdown.length > 0 ? notesMarkdown : undefined,
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleTrash() {
    if (inbox.isTriaging) {
      return;
    }
    await inbox.trashItems([item.relativePath]);
  }

  async function handleReuseExisting(allowMoveFromGroup = false) {
    if (inbox.isTriaging || !primaryDuplicate) {
      return;
    }
    const shouldCreateGroup = isCreatingNewGroup && (!hasGroupConflict || allowMoveFromGroup);
    if (shouldCreateGroup && trimmedNewGroupTitle.length === 0) {
      return;
    }
    await inbox.reuseExistingItem(
      {
        assetId: primaryDuplicate.assetId,
        lessonId: selectedLessonId || undefined,
        themeIds: isAddingToExistingGroup || shouldCreateGroup ? [] : selectedThemeIds,
        tagNames: isAddingToExistingGroup || shouldCreateGroup ? [] : selectedTagNames,
        groupId:
          !shouldCreateGroup && existingGroupId && (!hasGroupConflict || allowMoveFromGroup)
            ? existingGroupId
            : undefined,
        allowMoveFromGroup,
        inboxRelativePath: item.relativePath,
      },
      shouldCreateGroup
        ? {
            createGroup: {
              title: trimmedNewGroupTitle,
              themeIds: selectedThemeIds,
              tagNames: selectedTagNames,
            },
          }
        : undefined
    );
  }

  async function handleOpenExistingAsset(assetId: string) {
    await vaultStore.selectNav({ kind: 'all' });
    await vaultStore.inspector.openById(assetId);
  }

  async function handleSelectReplacementTarget(targetAsset: Asset) {
    replacePickerOpen = false;
    await replacement.beginReplacement({
      assetId: targetAsset.id,
      source: { kind: 'inboxRelativePath', relativePath: item.relativePath },
    });
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (replacePickerOpen || replacement.pending !== null) {
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (canFile) {
        event.preventDefault();
        void handleFileAndNext();
      }
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  data-testid="inbox-triage-panel"
  class="shrink-0 border-t border-slate-200 bg-white px-6 py-4 shadow-[0_-2px_10px_rgba(15,23,42,0.04)]"
>
  <div class="mx-auto flex max-w-4xl flex-col gap-3">
    {#if primaryDuplicate && duplicateSummary}
      <div
        data-testid="inbox-duplicate-banner"
        class="flex flex-col gap-2 rounded-xl border border-amber-200 bg-amber-50/90 px-3.5 py-2.5 text-xs text-amber-950"
      >
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="flex min-w-0 flex-1 items-start gap-2">
            <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-600" />
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-1.5">
                <span class="font-semibold">Already in Vault: {primaryDuplicate.title}</span>
                {#if duplicateSummary.alreadyMade}
                  <span
                    class="inline-flex items-center gap-0.5 rounded-full bg-emerald-100 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-800"
                  >
                    <CheckCircle2 class="h-3 w-3" />
                    Already Made
                  </span>
                {/if}
              </div>
              <div class="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px] text-amber-900/80">
                {#if duplicateSummary.groupLabel}
                  <span class="inline-flex items-center gap-1">
                    <Folder class="h-3 w-3 text-amber-600" />
                    Asset Group: {duplicateSummary.groupLabel}
                  </span>
                {/if}
                {#if duplicateSummary.themeLabels.length > 0}
                  <span>Themes: {duplicateSummary.themeLabels.join(', ')}</span>
                {/if}
                {#if duplicateSummary.tagLabels.length > 0}
                  <span>Tags: {duplicateSummary.tagLabels.join(', ')}</span>
                {/if}
                {#if duplicateSummary.lessonLabels.length > 0}
                  <span>Lessons: {duplicateSummary.lessonLabels.join(', ')}</span>
                {/if}
              </div>
              {#if hasGroupConflict && duplicateSummary.groupLabel}
                <p class="mt-1 text-[11px] font-medium text-amber-900">
                  Currently in Asset Group: {duplicateSummary.groupLabel}. Choose whether to keep it there or move it to the selected group.
                </p>
              {/if}
            </div>
          </div>

          <button
            type="button"
            onclick={() => void handleOpenExistingAsset(primaryDuplicate.assetId)}
            class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-[11px] font-medium text-amber-900 transition hover:bg-amber-100/60"
          >
            <ExternalLink class="h-3 w-3" />
            <span>Open existing Asset</span>
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-2 pl-6">
          {#if hasGroupConflict}
            <button
              type="button"
              disabled={inbox.isTriaging}
              onclick={() => void handleReuseExisting(false)}
              class="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-2.5 py-1 text-[11px] font-semibold text-white transition hover:bg-amber-700 disabled:opacity-50"
            >
              <span>Keep in current group & trash Inbox file</span>
            </button>
            <button
              type="button"
              disabled={inbox.isTriaging || missingNewGroupTitle}
              onclick={() => void handleReuseExisting(true)}
              class="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-[11px] font-medium text-amber-900 transition hover:bg-amber-100/60 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <span>Move to this group & trash Inbox file</span>
            </button>
          {:else}
            <button
              type="button"
              disabled={inbox.isTriaging || missingNewGroupTitle}
              onclick={() => void handleReuseExisting(false)}
              class="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-2.5 py-1 text-[11px] font-semibold text-white transition hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <span>Use existing & trash Inbox file</span>
            </button>
          {/if}

          <button
            type="button"
            disabled={!canFile}
            onclick={() => void handleFileAndNext()}
            class="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-[11px] font-medium text-amber-900 transition hover:bg-amber-100/60 disabled:cursor-not-allowed disabled:opacity-50"
          >
            <span>File as new copy anyway</span>
          </button>
        </div>
      </div>
    {/if}

    <InboxClassificationFields
      mode="single"
      bind:selectedThemeIds
      bind:selectedTagNames
      bind:selectedLessonId
      bind:selectedGroupChoice
      bind:newGroupTitle
      resetKey={item.relativePath}
      onSelectionChange={handleSelectionChange}
    >
      {#snippet leadingFields()}
        <input
          type="text"
          aria-label="Asset title"
          placeholder="Asset title…"
          bind:value={title}
          class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-400 focus:outline-none"
        />
        <textarea
          aria-label="Asset notes"
          rows="1"
          placeholder="Optional notes…"
          bind:value={notesMarkdown}
          class="w-full resize-none rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-400 focus:outline-none"
        ></textarea>
      {/snippet}
    </InboxClassificationFields>

    <!-- Bottom action bar -->
    <div class="flex flex-wrap items-center justify-between gap-3 border-t border-slate-100 pt-2.5">
      <label class="inline-flex cursor-pointer items-center gap-2 text-xs text-slate-600">
        <input
          type="checkbox"
          checked={inbox.keepSelectionForNext}
          onchange={handleKeepSelectionToggle}
          class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500"
        />
        <span>Keep selection for next</span>
      </label>

      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={inbox.isTriaging}
          onclick={() => void handleTrash()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Trash2 class="h-3.5 w-3.5" />
          <span>Trash</span>
        </button>

        <button
          type="button"
          data-testid="inbox-replace-existing-btn"
          disabled={inbox.isTriaging || replacement.isInspecting || replacement.isReplacing}
          onclick={() => (replacePickerOpen = true)}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <RefreshCw class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
          <span>Update existing Asset…</span>
        </button>

        <button
          type="button"
          disabled={inbox.isTriaging}
          onclick={() => void handleMoveToUnassigned()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <FolderInput class="h-3.5 w-3.5 text-slate-400" />
          <span>Move to Unassigned</span>
        </button>

        <button
          type="button"
          disabled={!canFile}
          onclick={() => void handleFileAndNext()}
          class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:bg-slate-200 disabled:text-slate-400"
        >
          <Send class="h-3.5 w-3.5" />
          <span>File & Next</span>
          <kbd
            class="ml-0.5 rounded bg-black/15 px-1 py-0.5 text-[10px] font-medium text-white/90"
          >
            ⌘↵
          </kbd>
        </button>
      </div>
    </div>
  </div>
</div>

{#if replacePickerOpen}
  <ReplaceExistingAssetPickerModal
    inboxItem={item}
    onSelectAsset={(asset) => void handleSelectReplacementTarget(asset)}
    onClose={() => (replacePickerOpen = false)}
  />
{/if}
