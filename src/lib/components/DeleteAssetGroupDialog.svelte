<script lang="ts">
  import { AlertTriangle, BookOpen, Trash2, Ungroup } from 'lucide-svelte';
  import type { AssetGroup, LessonSummary } from '$lib/types';
  import { focusTrap } from '$lib/utils/focusTrap';

  interface Props {
    group: AssetGroup;
    affectedLessons: LessonSummary[];
    isLoadingLessons?: boolean;
    onUngroupAndKeep: () => Promise<void>;
    onDeleteGroupAndAssets: () => Promise<void>;
    onClose: () => void;
  }

  let {
    group,
    affectedLessons,
    isLoadingLessons = false,
    onUngroupAndKeep,
    onDeleteGroupAndAssets,
    onClose,
  }: Props = $props();

  let activeAction = $state<'ungroup' | 'delete' | null>(null);
  const isBusy = $derived(activeAction !== null);
  const memberCount = $derived(group.assets.length);
  const deleteAllLabel = $derived(
    memberCount === 0
      ? 'Delete empty Asset Group'
      : `Delete Asset Group & all ${memberCount} ${memberCount === 1 ? 'Asset' : 'Assets'}`
  );

  async function handleUngroup() {
    activeAction = 'ungroup';
    try {
      await onUngroupAndKeep();
    } finally {
      activeAction = null;
    }
  }

  async function handleDeleteAll() {
    activeAction = 'delete';
    try {
      await onDeleteGroupAndAssets();
    } finally {
      activeAction = null;
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !isBusy) {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-xs"
  role="presentation"
  onclick={(e) => {
    if (e.target === e.currentTarget && !isBusy) {
      onClose();
    }
  }}
>
  <div
    use:focusTrap={{ trap: true }}
    role="dialog"
    aria-modal="true"
    aria-label="Delete Asset Group"
    data-testid="delete-asset-group-dialog"
    class="lv-modal-enter w-full max-w-lg rounded-2xl border border-slate-200 bg-white p-6 shadow-2xl"
  >
    <div class="flex items-start gap-3">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-rose-50 text-rose-600"
      >
        <AlertTriangle class="h-5 w-5" />
      </div>
      <div class="min-w-0 flex-1">
        <h2 class="text-base font-semibold text-slate-900">Delete Asset Group?</h2>
        <p class="mt-1 text-sm text-slate-600">
          Choose how you want to remove
          <span class="font-semibold text-slate-900">"{group.title}"</span>
          {#if memberCount > 0}
            ({memberCount} {memberCount === 1 ? 'Asset' : 'Assets'})
          {:else}
            (empty Asset Group)
          {/if}
          from your Vault.
        </p>
        {#if memberCount > 0}
          <p class="mt-1.5 text-xs text-slate-500">
            <strong>Ungroup &amp; keep Assets</strong> releases every member back to standalone with
            this Asset Group&rsquo;s Themes and Tags and preserves Lesson links.
            <strong>{deleteAllLabel}</strong> moves all member files to macOS Trash and removes their
            records permanently.
          </p>
        {:else}
          <p class="mt-1.5 text-xs text-slate-500">
            This empty Asset Group will be removed from the Vault database.
          </p>
        {/if}
      </div>
    </div>

    {#if isLoadingLessons}
      <p class="mt-4 text-xs text-slate-600">Checking linked Lessons…</p>
    {:else if affectedLessons.length > 0}
      <div class="mt-4 rounded-xl border border-amber-200 bg-amber-50/70 p-3.5">
        <p class="text-xs font-semibold text-amber-900">
          Currently used in {affectedLessons.length}
          {affectedLessons.length === 1 ? 'Lesson' : 'Lessons'}:
        </p>
        <ul class="mt-2 max-h-36 space-y-1 overflow-y-auto text-xs text-amber-900">
          {#each affectedLessons as lesson (lesson.id)}
            <li class="flex items-center gap-1.5">
              <BookOpen class="h-3.5 w-3.5 shrink-0 text-amber-700" />
              <span class="truncate font-medium">{lesson.title}</span>
            </li>
          {/each}
        </ul>
        <p class="mt-2 text-[11px] text-amber-800">
          {#if memberCount > 0}
            Ungrouping converts these links to individual Assets; deleting all Assets removes them
            from {affectedLessons.length === 1 ? 'this Lesson' : 'all of these Lessons'}.
          {:else}
            Deleting this Asset Group will unlink it from {affectedLessons.length === 1
              ? 'this Lesson'
              : 'all of these Lessons'}.
          {/if}
        </p>
      </div>
    {:else}
      <p
        class="mt-4 rounded-xl border border-slate-100 bg-slate-50 px-3.5 py-2.5 text-xs text-slate-500"
      >
        Not currently used in any Lessons.
      </p>
    {/if}

    <div class="mt-6 flex flex-wrap items-center justify-end gap-2">
      <button
        type="button"
        disabled={isBusy}
        onclick={onClose}
        class="rounded-lg border border-slate-200 bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
      >
        Cancel
      </button>
      {#if memberCount > 0}
        <button
          type="button"
          disabled={isBusy}
          onclick={() => void handleUngroup()}
          class="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50 px-3.5 py-2 text-xs font-semibold text-indigo-800 transition hover:bg-indigo-100 disabled:opacity-50"
        >
          <Ungroup class="h-3.5 w-3.5" />
          <span>{activeAction === 'ungroup' ? 'Ungrouping…' : 'Ungroup & keep Assets'}</span>
        </button>
      {/if}
      <button
        type="button"
        disabled={isBusy}
        onclick={() => void handleDeleteAll()}
        class="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-rose-700 disabled:opacity-50"
      >
        <Trash2 class="h-3.5 w-3.5" />
        <span>{activeAction === 'delete' ? 'Deleting…' : deleteAllLabel}</span>
      </button>
    </div>
  </div>
</div>
