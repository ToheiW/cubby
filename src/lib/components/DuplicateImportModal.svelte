<script lang="ts">
  import { AlertTriangle, CheckCircle2, ExternalLink, Folder, Trash2, X } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import {
    buildDuplicateLocationSummary,
    getDuplicateActionOptions,
    getPrimaryDuplicateMatch,
    hasStandaloneMetadataToMerge,
    isGroupConflictForTarget,
    summarizeDuplicateReviewPlan,
    type DuplicateAction,
  } from '$lib/utils/duplicateDetection';
  import { focusTrap } from '$lib/utils/focusTrap';

  const vaultStore = useVaultStore();
  const pending = $derived(vaultStore.import.pendingDuplicateReview);

  const themesById = $derived.by(() => {
    const map = new Map<string, string>();
    for (const theme of vaultStore.themes) {
      map.set(theme.id, theme.name);
    }
    return map;
  });

  const plan = $derived.by(() => {
    if (!pending) {
      return { importCount: 0, reuseCount: 0, skipCount: 0, redundantPaths: [] };
    }
    return summarizeDuplicateReviewPlan(
      pending.nonDuplicatePaths.length,
      pending.duplicateItems,
      pending.decisions
    );
  });

  const primaryButtonLabel = $derived.by(() => {
    if (vaultStore.import.isResolvingDuplicates) {
      return 'Applying…';
    }
    const parts: string[] = [];
    if (plan.importCount > 0) {
      parts.push(`Import ${plan.importCount}`);
    }
    if (plan.reuseCount > 0) {
      parts.push(`Reuse ${plan.reuseCount}`);
    }
    if (parts.length === 0) {
      return plan.skipCount > 0 ? 'Skip duplicates' : 'Done';
    }
    return parts.join(' & ');
  });

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!pending) {
      return;
    }
    if (event.key === 'Escape' && !vaultStore.import.isResolvingDuplicates) {
      event.preventDefault();
      event.stopPropagation();
      vaultStore.import.cancelDuplicateReview();
    }
  }

  async function handleOpenExisting(assetId: string) {
    vaultStore.import.cancelDuplicateReview();
    await vaultStore.selectNav({ kind: 'all' });
    await vaultStore.inspector.openById(assetId);
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if pending}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
    role="presentation"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="dialog"
      aria-modal="true"
      aria-labelledby="duplicate-import-modal-title"
      data-testid="duplicate-import-modal"
      class="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
    >
      <!-- Header -->
      <div class="flex items-start justify-between gap-3 border-b border-slate-200 px-5 py-4">
        <div class="flex items-start gap-3">
          <span
            class="mt-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-amber-50 text-amber-600"
          >
            <AlertTriangle class="h-5 w-5" />
          </span>
          <div>
            <h2
              id="duplicate-import-modal-title"
              class="text-sm font-semibold text-slate-900"
            >
              {pending.duplicateItems.length === 1
                ? '1 file is already in your Vault'
                : `${pending.duplicateItems.length} files are already in your Vault`}
            </h2>
            <p class="mt-0.5 text-xs text-slate-500">
              Choose whether to reuse each existing Asset or import a separate copy.
              {#if pending.nonDuplicatePaths.length > 0}
                <span class="font-medium text-slate-700">
                  {pending.nonDuplicatePaths.length}
                  {pending.nonDuplicatePaths.length === 1 ? 'new file' : 'new files'} will import normally.
                </span>
              {/if}
            </p>
          </div>
        </div>

        <button
          type="button"
          aria-label="Close duplicate review"
          disabled={vaultStore.import.isResolvingDuplicates}
          onclick={() => vaultStore.import.cancelDuplicateReview()}
          class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- List of duplicate files -->
      <div class="min-h-0 flex-1 overflow-y-auto divide-y divide-slate-100 px-5 py-2">
        {#each pending.duplicateItems as item (item.sourcePath)}
          {@const match = getPrimaryDuplicateMatch(item.matches)}
          {#if match}
            {@const summary = buildDuplicateLocationSummary(match, themesById)}
            {@const isGroupConflict = isGroupConflictForTarget(match, pending.groupId)}
            {@const options = getDuplicateActionOptions(match, {
              lessonId: pending.lessonId,
              groupId: pending.groupId,
              hasStandaloneMetadata: hasStandaloneMetadataToMerge(pending.defaults),
            })}
            {@const currentAction = pending.decisions[item.sourcePath] ?? options[0].value}
            <div class="flex flex-col gap-2.5 py-3.5" data-testid="duplicate-import-row">
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-2">
                    <span class="truncate text-xs font-semibold text-slate-900" title={item.sourcePath}>
                      {item.filename}
                    </span>
                    {#if summary.alreadyMade}
                      <span
                        class="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700"
                      >
                        <CheckCircle2 class="h-3 w-3" />
                        Already Made
                      </span>
                    {/if}
                    {#if item.matches.length > 1}
                      <span class="rounded-full bg-slate-100 px-2 py-0.5 text-[10px] font-medium text-slate-600">
                        {item.matches.length} matches
                      </span>
                    {/if}
                  </div>

                  <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-slate-500">
                    <span class="text-slate-600">
                      Existing Asset: <strong class="font-medium text-slate-800">{match.title}</strong>
                    </span>
                    {#if summary.groupLabel}
                      <span class="inline-flex items-center gap-1 text-slate-600">
                        <Folder class="h-3 w-3 text-amber-500" />
                        {summary.groupLabel}
                      </span>
                    {/if}
                    {#if summary.themeLabels.length > 0}
                      <span>Themes: {summary.themeLabels.join(', ')}</span>
                    {/if}
                    {#if summary.tagLabels.length > 0}
                      <span>Tags: {summary.tagLabels.join(', ')}</span>
                    {/if}
                    {#if summary.lessonLabels.length > 0}
                      <span>Lessons: {summary.lessonLabels.join(', ')}</span>
                    {/if}
                  </div>

                  {#if isGroupConflict && summary.groupLabel}
                    <div
                      class="mt-1.5 inline-flex items-center gap-1.5 rounded-md border border-amber-200 bg-amber-50 px-2 py-1 text-[11px] font-medium text-amber-800"
                    >
                      <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" />
                      <span>Currently in Asset Group: {summary.groupLabel}</span>
                    </div>
                  {/if}
                </div>

                <div class="flex shrink-0 items-center gap-2">
                  <button
                    type="button"
                    onclick={() => void handleOpenExisting(match.assetId)}
                    class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900"
                    title="Open existing Asset in Library"
                  >
                    <ExternalLink class="h-3 w-3" />
                    Open
                  </button>
                  <select
                    aria-label="Action for {item.filename}"
                    value={currentAction}
                    disabled={vaultStore.import.isResolvingDuplicates}
                    onchange={(e) =>
                      vaultStore.import.setDuplicateDecision(
                        item.sourcePath,
                        (e.currentTarget as HTMLSelectElement).value as DuplicateAction
                      )}
                    class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-800 focus:border-emerald-400 focus:outline-none disabled:opacity-50"
                  >
                    {#each options as opt (opt.value)}
                      <option value={opt.value}>{opt.label}</option>
                    {/each}
                  </select>
                </div>
              </div>
            </div>
          {/if}
        {/each}
      </div>

      <!-- Footer -->
      <div class="flex flex-col gap-3 border-t border-slate-200 bg-slate-50 px-5 py-3.5">
        <label class="inline-flex cursor-pointer items-center gap-2 text-xs text-slate-700">
          <input
            type="checkbox"
            checked={pending.trashRedundantOriginals}
            disabled={vaultStore.import.isResolvingDuplicates || plan.redundantPaths.length === 0}
            onchange={(e) =>
              vaultStore.import.setTrashRedundantOriginals(
                (e.currentTarget as HTMLInputElement).checked
              )}
            class="h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500 disabled:opacity-50"
          />
          <Trash2 class="h-3.5 w-3.5 text-slate-400" />
          <span>Move skipped/reused original files to macOS Trash</span>
        </label>

        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            disabled={vaultStore.import.isResolvingDuplicates}
            onclick={() => vaultStore.import.cancelDuplicateReview()}
            class="rounded-lg border border-slate-200 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            Cancel
          </button>
          <button
            type="button"
            data-autofocus
            disabled={vaultStore.import.isResolvingDuplicates}
            onclick={() => void vaultStore.import.confirmDuplicateReview()}
            class="rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-emerald-700 disabled:opacity-50"
          >
            {primaryButtonLabel}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
