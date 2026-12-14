<script lang="ts">
  import {
    AlertTriangle,
    Check,
    ChevronDown,
    ChevronRight,
    Layers,
    Pencil,
    Quote,
    Sparkles,
    Star,
    Trash2,
    TrendingUp,
    UnfoldVertical,
    FoldVertical,
  } from 'lucide-svelte';
  import type {
    CollationGroup,
    CollationGroupType,
    LearningDomain,
    ReportObservationItem,
  } from '$lib/types';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import { extractIsoDate, formatShortWindowRange } from '$lib/utils/dailyLogFormat';

  interface Props {
    reportId: string;
    sectionKey: string;
    observations: ReportObservationItem[];
    collationGroups: CollationGroup[];
    domainById: Map<string, LearningDomain>;
    isMutating: boolean;
    onToggleCite: (observationId: string) => void;
    onCreateGroup: (
      groupType: CollationGroupType,
      observationIds: string[],
      summaryText?: string
    ) => Promise<boolean>;
    onUpdateGroupSummary: (groupId: string, summaryText: string) => Promise<boolean>;
    onDeleteGroup: (groupId: string) => Promise<void>;
    onSetUnfolded: (observationId: string, unfolded: boolean) => Promise<void>;
  }

  let {
    reportId,
    sectionKey,
    observations,
    collationGroups,
    domainById,
    isMutating,
    onToggleCite,
    onCreateGroup,
    onUpdateGroupSummary,
    onDeleteGroup,
    onSetUnfolded,
  }: Props = $props();

  let selectedIds = $state<string[]>([]);
  let pendingGroupType = $state<CollationGroupType | null>(null);
  let newProgressionSummary = $state('');
  let expandedClusterIds = $state<Record<string, boolean>>({});
  let editingGroupId = $state<string | null>(null);
  let editingSummaryDraft = $state('');

  let lastReportId = '';
  $effect(() => {
    const currentReportId = reportId;
    if (lastReportId && currentReportId !== lastReportId) {
      selectedIds = [];
      pendingGroupType = null;
      newProgressionSummary = '';
      expandedClusterIds = {};
      editingGroupId = null;
      editingSummaryDraft = '';
    }
    lastReportId = currentReportId;
  });

  const itemById = $derived.by(() => {
    const map = new Map<string, ReportObservationItem>();
    for (const item of observations) {
      map.set(item.observation.id, item);
    }
    return map;
  });

  // Observations rendered inside each collation group (excluding observations durably unfolded by the teacher)
  const groupRenderRows = $derived.by(() =>
    collationGroups.map((group) => {
      const members = group.observationIds
        .map((id) => itemById.get(id))
        .filter((item): item is ReportObservationItem => Boolean(item));
      const foldedMembers = members.filter((item) => !item.unfolded);
      return {
        group,
        members,
        foldedMembers,
      };
    })
  );

  // Observations rendered standalone: ungrouped observations OR durably unfolded observations
  const standaloneObservations = $derived.by(() =>
    observations.filter((item) => item.collationGroupIds.length === 0 || item.unfolded)
  );

  const validSelectedIds = $derived.by(() => {
    const available = new Set(observations.map((item) => item.observation.id));
    return selectedIds.filter((id) => available.has(id));
  });

  function toggleSelected(observationId: string) {
    if (selectedIds.includes(observationId)) {
      selectedIds = selectedIds.filter((id) => id !== observationId);
    } else {
      selectedIds = [...selectedIds, observationId];
    }
  }

  function clearSelection() {
    selectedIds = [];
    pendingGroupType = null;
    newProgressionSummary = '';
  }

  async function confirmCreateGroup(groupType: CollationGroupType) {
    if (validSelectedIds.length < 2) {
      return;
    }
    const targetReportId = reportId;
    const ok = await onCreateGroup(
      groupType,
      validSelectedIds,
      groupType === 'progression' ? newProgressionSummary.trim() || undefined : undefined
    );
    if (ok && reportId === targetReportId) {
      clearSelection();
    }
  }

  function startEditSummary(group: CollationGroup) {
    editingGroupId = group.id;
    editingSummaryDraft = group.summaryText ?? '';
  }

  async function saveEditSummary(groupId: string) {
    const targetReportId = reportId;
    const ok = await onUpdateGroupSummary(groupId, editingSummaryDraft);
    if (ok && reportId === targetReportId && editingGroupId === groupId) {
      editingGroupId = null;
      editingSummaryDraft = '';
    }
  }

  function formatPreviousPeriod(item: ReportObservationItem): string {
    const prev = item.usedInPreviousReport;
    if (!prev) {
      return '';
    }
    if (prev.periodLabel && prev.periodLabel.trim().length > 0) {
      return prev.periodLabel.trim();
    }
    return formatShortWindowRange(prev.periodStart, prev.periodEnd);
  }
</script>

{#snippet observationCard(item: ReportObservationItem, inGroup: boolean)}
  {@const obs = item.observation}
  {@const isSelected = validSelectedIds.includes(obs.id)}
  <article
    data-testid={`report-obs-card-${obs.id}`}
    class="rounded-xl border px-3 py-2.5 transition {item.citedInReport
      ? 'border-emerald-300 bg-emerald-50/40'
      : 'border-slate-200 bg-white'}"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="flex min-w-0 items-start gap-2">
        {#if !inGroup}
          <input
            type="checkbox"
            aria-label={`Select observation from ${extractIsoDate(obs.observedAt)} for grouping`}
            checked={isSelected}
            onchange={() => toggleSelected(obs.id)}
            class="mt-0.5 h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500"
          />
        {/if}
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
            <span class="font-medium tabular-nums text-slate-600">
              {extractIsoDate(obs.observedAt)}
            </span>
            {#if obs.contextText}
              <span>· {obs.contextText}</span>
            {/if}
            {#if obs.isQuote}
              <span
                class="inline-flex items-center gap-0.5 rounded-full bg-violet-100 px-1.5 py-0.5 text-[10px] font-semibold text-violet-700"
              >
                <Quote class="h-2.5 w-2.5" aria-hidden="true" />
                <span>Quote</span>
              </span>
            {/if}
            {#if obs.isMilestone}
              <span
                class="inline-flex items-center gap-0.5 rounded-full bg-amber-100 px-1.5 py-0.5 text-[10px] font-semibold text-amber-800"
              >
                <Sparkles class="h-2.5 w-2.5" aria-hidden="true" />
                <span>Milestone</span>
              </span>
            {/if}
            {#if obs.starred}
              <Star class="h-3 w-3 fill-amber-400 text-amber-400" aria-label="Starred" />
            {/if}
            {#if item.unfolded && item.collationGroupIds.length > 0}
              <span
                data-testid={`unfolded-badge-${obs.id}`}
                class="inline-flex items-center rounded-full bg-sky-100 px-1.5 py-0.5 text-[10px] font-semibold text-sky-700"
              >
                Unfolded
              </span>
            {/if}
          </div>

          {#if item.usedInPreviousReport}
            <div
              data-testid={`quote-reuse-warning-${obs.id}`}
              class="mt-1.5 inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 px-2 py-0.5 text-[11px] font-semibold text-amber-800"
            >
              <AlertTriangle class="h-3 w-3 shrink-0 text-amber-600" aria-hidden="true" />
              <span>⚠ Used in {formatPreviousPeriod(item)}</span>
            </div>
          {/if}

          <p
            class="mt-1.5 whitespace-pre-wrap text-xs leading-relaxed text-slate-800 {obs.isQuote
              ? 'italic text-slate-900'
              : ''}"
          >
            {obs.rawText}
          </p>

          {#if obs.domainIds.length > 0}
            <div class="mt-2 flex flex-wrap items-center gap-1">
              {#each obs.domainIds as domainId (domainId)}
                {@const domain = domainById.get(domainId)}
                {#if domain}
                  {@const palette = getClassroomColorOption(domain.colorToken)}
                  <span
                    class="rounded-full px-1.5 py-0.5 text-[10px] font-medium {palette.badgeBgClass} {palette.badgeTextClass}"
                  >
                    #{domain.name}
                  </span>
                {/if}
              {/each}
            </div>
          {/if}
        </div>
      </div>

      <div class="flex shrink-0 flex-col items-end gap-1">
        <button
          type="button"
          data-testid={`cite-obs-btn-${obs.id}`}
          aria-pressed={item.citedInReport}
          disabled={isMutating}
          onclick={() => onToggleCite(obs.id)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-semibold transition disabled:opacity-60 {item.citedInReport
            ? 'border-emerald-500 bg-emerald-600 text-white hover:bg-emerald-700'
            : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50'}"
        >
          {#if item.citedInReport}
            <Check class="h-3 w-3" aria-hidden="true" />
            <span>Cited</span>
          {:else}
            <span>Cite</span>
          {/if}
        </button>

        {#if inGroup}
          <button
            type="button"
            data-testid={`unfold-obs-btn-${obs.id}`}
            disabled={isMutating}
            onclick={() => void onSetUnfolded(obs.id, true)}
            class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
          >
            <UnfoldVertical class="h-3 w-3" aria-hidden="true" />
            <span>Unfold</span>
          </button>
        {:else if item.unfolded && item.collationGroupIds.length > 0}
          <button
            type="button"
            data-testid={`refold-obs-btn-${obs.id}`}
            disabled={isMutating}
            onclick={() => void onSetUnfolded(obs.id, false)}
            class="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium text-sky-700 transition hover:bg-sky-50"
          >
            <FoldVertical class="h-3 w-3" aria-hidden="true" />
            <span>Re-fold</span>
          </button>
        {/if}
      </div>
    </div>
  </article>
{/snippet}

<div data-testid={`evidence-column-${sectionKey}`} class="space-y-2.5">
  {#if validSelectedIds.length >= 2}
    <div
      data-testid={`group-selection-bar-${sectionKey}`}
      class="rounded-xl border border-emerald-200 bg-emerald-50/70 p-2.5"
    >
      <div class="flex flex-wrap items-center justify-between gap-2">
        <span class="text-xs font-semibold text-emerald-900">
          {validSelectedIds.length} observations selected
        </span>
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={isMutating}
            onclick={() => (pendingGroupType = 'progression')}
            class="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-2.5 py-1 text-[11px] font-semibold text-white transition hover:bg-emerald-700"
          >
            <TrendingUp class="h-3 w-3" aria-hidden="true" />
            <span>Group as Progression</span>
          </button>
          <button
            type="button"
            disabled={isMutating}
            onclick={() => void confirmCreateGroup('duplicate_cluster')}
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 transition hover:bg-slate-50"
          >
            <Layers class="h-3 w-3" aria-hidden="true" />
            <span>Duplicate Cluster</span>
          </button>
          <button
            type="button"
            onclick={clearSelection}
            class="rounded-lg px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-white/70"
          >
            Clear
          </button>
        </div>
      </div>

      {#if pendingGroupType === 'progression'}
        <div class="mt-2 flex items-center gap-2">
          <input
            type="text"
            aria-label="Progression growth summary"
            placeholder="Optional growth summary (e.g., Grew from needing help to leading peers)…"
            bind:value={newProgressionSummary}
            onkeydown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                if (!isMutating) {
                  void confirmCreateGroup('progression');
                }
              } else if (event.key === 'Escape') {
                event.preventDefault();
                event.stopPropagation();
                pendingGroupType = null;
                newProgressionSummary = '';
              }
            }}
            class="min-w-0 flex-1 rounded-lg border border-emerald-300 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-emerald-500 focus:outline-none"
          />
          <button
            type="button"
            disabled={isMutating}
            onclick={() => void confirmCreateGroup('progression')}
            class="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800"
          >
            Create Progression
          </button>
        </div>
      {/if}
    </div>
  {/if}

  {#each groupRenderRows as row (row.group.id)}
    {@const isProgression = row.group.groupType === 'progression'}
    {@const isClusterExpanded = expandedClusterIds[row.group.id] ?? false}
    <div
      data-testid={`collation-group-${row.group.id}`}
      class="rounded-xl border p-3 {isProgression
        ? 'border-indigo-200 bg-indigo-50/40'
        : 'border-slate-300 bg-slate-50/80'}"
    >
      <div class="flex items-start justify-between gap-2">
        <div class="flex min-w-0 items-center gap-1.5">
          {#if isProgression}
            <TrendingUp class="h-3.5 w-3.5 shrink-0 text-indigo-600" aria-hidden="true" />
            <span class="text-xs font-semibold text-indigo-900">
              Progression ({row.foldedMembers.length})
            </span>
          {:else}
            <button
              type="button"
              aria-expanded={isClusterExpanded}
              onclick={() =>
                (expandedClusterIds = {
                  ...expandedClusterIds,
                  [row.group.id]: !isClusterExpanded,
                })}
              class="inline-flex items-center gap-1 text-xs font-semibold text-slate-800 hover:text-slate-950"
            >
              {#if isClusterExpanded}
                <ChevronDown class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
              {:else}
                <ChevronRight class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
              {/if}
              <Layers class="h-3.5 w-3.5 text-slate-600" aria-hidden="true" />
              <span>Duplicate Cluster ({row.foldedMembers.length})</span>
            </button>
          {/if}
        </div>

        <div class="flex shrink-0 items-center gap-1">
          {#if isProgression && editingGroupId !== row.group.id}
            <button
              type="button"
              aria-label="Edit progression summary"
              onclick={() => startEditSummary(row.group)}
              class="rounded-md p-1 text-slate-500 hover:bg-white hover:text-slate-800"
            >
              <Pencil class="h-3 w-3" aria-hidden="true" />
            </button>
          {/if}
          <button
            type="button"
            aria-label="Delete collation group"
            disabled={isMutating}
            onclick={() => void onDeleteGroup(row.group.id)}
            class="rounded-md p-1 text-slate-400 hover:bg-white hover:text-rose-600"
          >
            <Trash2 class="h-3 w-3" aria-hidden="true" />
          </button>
        </div>
      </div>

      {#if isProgression}
        {#if editingGroupId === row.group.id}
          <div class="mt-2 flex items-center gap-1.5">
            <input
              type="text"
              aria-label="Edit progression growth summary"
              bind:value={editingSummaryDraft}
              onkeydown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  if (!isMutating) {
                    void saveEditSummary(row.group.id);
                  }
                } else if (event.key === 'Escape') {
                  event.preventDefault();
                  event.stopPropagation();
                  editingGroupId = null;
                  editingSummaryDraft = '';
                }
              }}
              class="min-w-0 flex-1 rounded-lg border border-indigo-300 bg-white px-2.5 py-1 text-xs text-slate-900 focus:border-indigo-500 focus:outline-none"
            />
            <button
              type="button"
              disabled={isMutating}
              onclick={() => void saveEditSummary(row.group.id)}
              class="rounded-lg bg-indigo-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-indigo-700"
            >
              Save
            </button>
            <button
              type="button"
              onclick={() => (editingGroupId = null)}
              class="rounded-lg px-2 py-1 text-[11px] text-slate-600 hover:bg-white"
            >
              Cancel
            </button>
          </div>
        {:else if row.group.summaryText}
          <p class="mt-1.5 text-xs font-medium text-indigo-950">{row.group.summaryText}</p>
        {:else}
          <button
            type="button"
            onclick={() => startEditSummary(row.group)}
            class="mt-1 text-[11px] font-medium text-indigo-600 hover:text-indigo-800"
          >
            + Add growth summary
          </button>
        {/if}
      {/if}

      {#if row.foldedMembers.length === 0}
        <p class="mt-2 text-[11px] italic text-slate-500">
          All observations in this group are unfolded below.
        </p>
      {:else if isProgression || isClusterExpanded}
        <div class="mt-2 space-y-2 border-l-2 border-slate-200 pl-2.5">
          {#each row.foldedMembers as member (member.observation.id)}
            {@render observationCard(member, true)}
          {/each}
        </div>
      {:else}
        <p class="mt-1.5 truncate text-xs text-slate-600">
          {row.foldedMembers[0].observation.rawText}
          {#if row.foldedMembers.length > 1}
            <span class="text-slate-400"> (+{row.foldedMembers.length - 1} more)</span>
          {/if}
        </p>
      {/if}
    </div>
  {/each}

  {#if standaloneObservations.length === 0 && groupRenderRows.length === 0}
    <p class="rounded-xl border border-dashed border-slate-200 px-3 py-4 text-center text-xs text-slate-400">
      No observations in this window yet.
    </p>
  {:else}
    {#each standaloneObservations as item (item.observation.id)}
      {@render observationCard(item, false)}
    {/each}
  {/if}
</div>
