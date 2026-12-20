<script lang="ts">
  import { AlertTriangle, CheckSquare, FolderInput, Send, Trash2, X } from 'lucide-svelte';
  import { useInboxStore, useVaultStore } from '$lib/context/appContext';
  import type { InboxItem, ReuseExistingAssetInput } from '$lib/types';
  import {
    getPrimaryDuplicateMatch,
    isGroupConflictForTarget,
  } from '$lib/utils/duplicateDetection';
  import InboxClassificationFields, {
    NEW_GROUP_SENTINEL,
  } from './InboxClassificationFields.svelte';

  interface Props {
    items: InboxItem[];
  }

  let { items }: Props = $props();

  const vaultStore = useVaultStore();
  const inbox = useInboxStore();

  let selectedThemeIds = $state<string[]>([]);
  let selectedTagNames = $state<string[]>([]);
  let selectedLessonId = $state('');
  let selectedGroupChoice = $state('');
  let newGroupTitle = $state('');

  let lastVaultGeneration = $state<number>(-1);

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);
  const existingGroupId = $derived(isAddingToExistingGroup ? selectedGroupChoice : null);
  const trimmedNewGroupTitle = $derived(isCreatingNewGroup ? newGroupTitle.trim() : '');

  const duplicateItems = $derived(
    items.filter((item) => (item.duplicateMatches?.length ?? 0) > 0)
  );
  const newItems = $derived(
    items.filter((item) => (item.duplicateMatches?.length ?? 0) === 0)
  );

  const canFile = $derived.by(() => {
    if (inbox.isTriaging || items.length === 0) {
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

  // Reset staged batch form fields on Vault switch
  $effect(() => {
    const currentGen = vaultStore.vaultGeneration;
    if (currentGen === lastVaultGeneration) {
      return;
    }
    lastVaultGeneration = currentGen;
    selectedThemeIds = [];
    selectedTagNames = [];
    selectedLessonId = '';
    selectedGroupChoice = '';
    newGroupTitle = '';
  });

  async function handleBatchFile() {
    if (!canFile) {
      return;
    }
    await inbox.fileItems({
      relativePaths: items.map((item) => item.relativePath),
      themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
      tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
      lessonId: selectedLessonId || undefined,
      groupId: existingGroupId ?? undefined,
      createGroupTitle: isCreatingNewGroup ? trimmedNewGroupTitle : undefined,
      allowUnassigned: false,
    });
  }

  async function handleBatchMoveToUnassigned() {
    if (inbox.isTriaging || items.length === 0) {
      return;
    }
    await inbox.fileItems({
      relativePaths: items.map((item) => item.relativePath),
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleBatchTrash() {
    if (inbox.isTriaging || items.length === 0) {
      return;
    }
    await inbox.trashItems(items.map((item) => item.relativePath));
  }

  const missingNewGroupTitle = $derived(isCreatingNewGroup && trimmedNewGroupTitle.length === 0);

  async function handleReuseDuplicatesAndFileNew() {
    if (inbox.isTriaging || duplicateItems.length === 0 || missingNewGroupTitle) {
      return;
    }
    const duplicateResolutions: Array<{
      input: ReuseExistingAssetInput;
      attachToCreatedGroup?: boolean;
    }> = [];
    for (const item of duplicateItems) {
      const match = getPrimaryDuplicateMatch(item.duplicateMatches);
      if (!match) {
        continue;
      }
      if (isCreatingNewGroup) {
        const conflict = Boolean(match.groupId);
        duplicateResolutions.push({
          attachToCreatedGroup: !conflict,
          input: {
            assetId: match.assetId,
            lessonId: selectedLessonId || undefined,
            themeIds: [],
            tagNames: [],
            groupId: undefined,
            allowMoveFromGroup: false,
            inboxRelativePath: item.relativePath,
          },
        });
      } else {
        const conflict = isGroupConflictForTarget(match, existingGroupId);
        duplicateResolutions.push({
          attachToCreatedGroup: false,
          input: {
            assetId: match.assetId,
            lessonId: selectedLessonId || undefined,
            themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
            tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
            groupId: existingGroupId && !conflict ? existingGroupId : undefined,
            allowMoveFromGroup: false,
            inboxRelativePath: item.relativePath,
          },
        });
      }
    }

    const canFileRemaining =
      newItems.length > 0 &&
      (isCreatingNewGroup
        ? trimmedNewGroupTitle.length > 0
        : existingGroupId !== null ||
          selectedThemeIds.length > 0 ||
          selectedTagNames.length > 0 ||
          selectedLessonId !== '');

    await inbox.resolveBatchDuplicates({
      createGroup: isCreatingNewGroup
        ? {
            title: trimmedNewGroupTitle,
            themeIds: selectedThemeIds,
            tagNames: selectedTagNames,
          }
        : null,
      duplicateResolutions,
      fileNewInput: canFileRemaining
        ? {
            relativePaths: newItems.map((item) => item.relativePath),
            themeIds: isAddingToExistingGroup ? [] : selectedThemeIds,
            tagNames: isAddingToExistingGroup ? [] : selectedTagNames,
            lessonId: selectedLessonId || undefined,
            groupId: existingGroupId ?? undefined,
            createGroupTitle: isCreatingNewGroup ? trimmedNewGroupTitle : undefined,
            allowUnassigned: false,
          }
        : null,
    });
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      if (canFile) {
        event.preventDefault();
        void handleBatchFile();
      }
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<section
  data-testid="inbox-batch-triage-panel"
  class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <!-- Batch header -->
  <div
    class="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 bg-white px-6 py-4"
  >
    <div class="flex items-center gap-2.5">
      <span
        class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-emerald-50 text-emerald-600"
      >
        <CheckSquare class="h-4 w-4" />
      </span>
      <div>
        <h2 class="text-sm font-semibold text-slate-900">
          {items.length} {items.length === 1 ? 'item' : 'items'} selected
        </h2>
        <p class="text-xs text-slate-500">
          File, group, link to a Lesson, move to Unassigned, or trash all selected files at once.
        </p>
      </div>
    </div>

    <button
      type="button"
      onclick={() => inbox.clearSelection()}
      class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
    >
      <X class="h-3.5 w-3.5 text-slate-400" />
      <span>Clear selection</span>
    </button>
  </div>

  <!-- Main scrollable batch workspace -->
  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    <div class="mx-auto flex max-w-3xl flex-col gap-5">
      {#if duplicateItems.length > 0}
        <div
          data-testid="inbox-batch-duplicate-banner"
          class="flex flex-col gap-2.5 rounded-xl border border-amber-200 bg-amber-50 p-4 text-xs text-amber-950"
        >
          <div class="flex items-start gap-2.5">
            <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0 text-amber-600" />
            <div>
              <p class="font-semibold">
                {duplicateItems.length === 1
                  ? '1 selected item is already in your Vault'
                  : `${duplicateItems.length} selected items are already in your Vault`}
              </p>
              <p class="mt-0.5 text-[11px] text-amber-900/80">
                Reuse existing Assets to avoid duplicates and move the redundant Inbox {duplicateItems.length === 1 ? 'copy' : 'copies'} to Trash. Any Asset already in a different Asset Group stays in its current group.
              </p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2 pl-6">
            <button
              type="button"
              disabled={inbox.isTriaging || missingNewGroupTitle || (newItems.length > 0 && !canFile)}
              onclick={() => void handleReuseDuplicatesAndFileNew()}
              class="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-amber-700 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <span>
                {newItems.length > 0
                  ? `Reuse existing & file ${newItems.length} new`
                  : `Reuse existing & trash ${duplicateItems.length} Inbox ${duplicateItems.length === 1 ? 'file' : 'files'}`}
              </span>
            </button>
            <button
              type="button"
              disabled={!canFile}
              onclick={() => void handleBatchFile()}
              class="inline-flex items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-xs font-medium text-amber-900 transition hover:bg-amber-100/60 disabled:cursor-not-allowed disabled:opacity-50"
            >
              <span>File all as new copies</span>
            </button>
          </div>
        </div>
      {/if}

      <!-- Compact summary of checked filenames -->
      <div class="rounded-xl border border-slate-200 bg-white p-4 shadow-2xs">
        <div class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-slate-500">
          Selected files
        </div>
        <ul class="flex max-h-40 flex-wrap gap-1.5 overflow-y-auto">
          {#each items as item (item.relativePath)}
            <li
              class="inline-flex max-w-full items-center gap-1.5 rounded-md border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-700"
            >
              <span class="truncate font-medium" title={item.relativePath}>{item.filename}</span>
              {#if item.subfolder}
                <span class="truncate text-[11px] text-slate-400">({item.subfolder})</span>
              {/if}
              <button
                type="button"
                aria-label="Remove {item.filename} from selection"
                onclick={() => inbox.toggleItemSelected(item.relativePath)}
                class="rounded p-0.5 text-slate-400 transition hover:bg-slate-200 hover:text-slate-700"
              >
                <X class="h-3 w-3" />
              </button>
            </li>
          {/each}
        </ul>
      </div>

      <!-- Bulk classification & destination controls -->
      <div class="flex flex-col gap-4 rounded-xl border border-slate-200 bg-white p-5 shadow-2xs">
        <InboxClassificationFields
          mode="batch"
          bind:selectedThemeIds
          bind:selectedTagNames
          bind:selectedLessonId
          bind:selectedGroupChoice
          bind:newGroupTitle
        />
      </div>
    </div>
  </div>

  <!-- Bottom action bar -->
  <div
    class="shrink-0 border-t border-slate-200 bg-white px-6 py-4 shadow-[0_-2px_10px_rgba(15,23,42,0.04)]"
  >
    <div class="mx-auto flex max-w-3xl flex-wrap items-center justify-end gap-2">
      <button
        type="button"
        disabled={inbox.isTriaging || items.length === 0}
        onclick={() => void handleBatchTrash()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>Trash</span>
      </button>

      <button
        type="button"
        disabled={inbox.isTriaging || items.length === 0}
        onclick={() => void handleBatchMoveToUnassigned()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-slate-300 hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <FolderInput class="h-3.5 w-3.5 text-slate-400" />
        <span>Move to Unassigned</span>
      </button>

      <button
        type="button"
        disabled={!canFile}
        onclick={() => void handleBatchFile()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:bg-slate-200 disabled:text-slate-400"
      >
        <Send class="h-3.5 w-3.5" />
        <span>File {items.length} {items.length === 1 ? 'item' : 'items'}</span>
        <kbd
          class="ml-0.5 rounded bg-black/15 px-1 py-0.5 text-[10px] font-medium text-white/90"
        >
          ⌘↵
        </kbd>
      </button>
    </div>
  </div>
</section>
