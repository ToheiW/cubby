<script lang="ts">
  import { FolderInput, Send, Trash2 } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { InboxItem } from '$lib/types';
  import InboxClassificationFields, {
    NEW_GROUP_SENTINEL,
  } from './InboxClassificationFields.svelte';

  interface Props {
    item: InboxItem;
  }

  let { item }: Props = $props();

  const vaultStore = useVaultStore();

  let title = $state('');
  let notesMarkdown = $state('');
  let selectedThemeIds = $state<string[]>([]);
  let selectedTagNames = $state<string[]>([]);
  let selectedLessonId = $state('');
  let selectedGroupChoice = $state('');
  let newGroupTitle = $state('');

  let lastItemPath = $state<string | null>(null);
  let lastVaultGeneration = $state<number>(-1);

  const isAddingToExistingGroup = $derived(
    selectedGroupChoice !== '' && selectedGroupChoice !== NEW_GROUP_SENTINEL
  );
  const isCreatingNewGroup = $derived(selectedGroupChoice === NEW_GROUP_SENTINEL);
  const existingGroupId = $derived(isAddingToExistingGroup ? selectedGroupChoice : null);
  const trimmedNewGroupTitle = $derived(isCreatingNewGroup ? newGroupTitle.trim() : '');

  const canFile = $derived.by(() => {
    if (vaultStore.isTriagingInbox) {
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

    if (vaultStore.inboxKeepSelectionForNext) {
      const validThemeIds = new Set(vaultStore.themes.map((t) => t.id));
      selectedThemeIds = vaultStore.inboxStickyThemeIds.filter((id) => validThemeIds.has(id));
      selectedTagNames = [...vaultStore.inboxStickyTagNames];
    } else {
      selectedThemeIds = [];
      selectedTagNames = [];
    }
  });

  function handleSelectionChange(themeIds: string[], tagNames: string[]) {
    if (vaultStore.inboxKeepSelectionForNext) {
      vaultStore.saveInboxStickySelection(themeIds, tagNames);
    }
  }

  function handleKeepSelectionToggle(event: Event) {
    const checked = (event.currentTarget as HTMLInputElement).checked;
    vaultStore.setInboxKeepSelectionForNext(checked);
    if (checked) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }
  }

  async function handleFileAndNext() {
    if (!canFile) {
      return;
    }
    if (vaultStore.inboxKeepSelectionForNext && !isAddingToExistingGroup) {
      vaultStore.saveInboxStickySelection(selectedThemeIds, selectedTagNames);
    }

    const trimmedTitle = title.trim();
    await vaultStore.fileInboxItems({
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
    if (vaultStore.isTriagingInbox) {
      return;
    }
    const trimmedTitle = title.trim();
    await vaultStore.fileInboxItems({
      relativePaths: [item.relativePath],
      title: trimmedTitle.length > 0 ? trimmedTitle : undefined,
      notesMarkdown: notesMarkdown.length > 0 ? notesMarkdown : undefined,
      themeIds: [],
      tagNames: [],
      allowUnassigned: true,
    });
  }

  async function handleTrash() {
    if (vaultStore.isTriagingInbox) {
      return;
    }
    await vaultStore.trashInboxItems([item.relativePath]);
  }

  function handleWindowKeydown(event: KeyboardEvent) {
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
          checked={vaultStore.inboxKeepSelectionForNext}
          onchange={handleKeepSelectionToggle}
          class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500"
        />
        <span>Keep selection for next</span>
      </label>

      <div class="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={vaultStore.isTriagingInbox}
          onclick={() => void handleTrash()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 disabled:cursor-not-allowed disabled:opacity-50"
        >
          <Trash2 class="h-3.5 w-3.5" />
          <span>Trash</span>
        </button>

        <button
          type="button"
          disabled={vaultStore.isTriagingInbox}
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
