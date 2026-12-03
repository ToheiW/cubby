<script lang="ts">
  import { CheckSquare, FolderInput, Send, Trash2, X } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { InboxItem } from '$lib/types';
  import InboxClassificationFields, {
    NEW_GROUP_SENTINEL,
  } from './InboxClassificationFields.svelte';

  interface Props {
    items: InboxItem[];
  }

  let { items }: Props = $props();

  const vaultStore = useVaultStore();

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

  const canFile = $derived.by(() => {
    if (vaultStore.isTriagingInbox || items.length === 0) {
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
    await vaultStore.fileInboxItems({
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
    if (vaultStore.isTriagingInbox || items.length === 0) {
      return;
    }
    await vaultStore.fileInboxItems({
      relativePaths: items.map((item) => item.relativePath),
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleBatchTrash() {
    if (vaultStore.isTriagingInbox || items.length === 0) {
      return;
    }
    await vaultStore.trashInboxItems(items.map((item) => item.relativePath));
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
      onclick={() => vaultStore.clearInboxSelection()}
      class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50"
    >
      <X class="h-3.5 w-3.5 text-slate-400" />
      <span>Clear selection</span>
    </button>
  </div>

  <!-- Main scrollable batch workspace -->
  <div class="min-h-0 flex-1 overflow-y-auto p-6">
    <div class="mx-auto flex max-w-3xl flex-col gap-5">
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
                onclick={() => vaultStore.toggleInboxItemSelected(item.relativePath)}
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
        disabled={vaultStore.isTriagingInbox || items.length === 0}
        onclick={() => void handleBatchTrash()}
        class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>Trash</span>
      </button>

      <button
        type="button"
        disabled={vaultStore.isTriagingInbox || items.length === 0}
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
