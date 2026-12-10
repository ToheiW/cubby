<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    AlertCircle,
    AlertTriangle,
    Check,
    CheckCheck,
    CheckCircle2,
    ClipboardCheck,
    ExternalLink,
    File,
    FileText,
    Image,
    Loader2,
    Package,
    PackageCheck,
    Plus,
    Printer,
    RotateCcw,
    SlidersHorizontal,
    X,
  } from 'lucide-svelte';
  import type {
    PrepChecklistAssetItem,
    PrepChecklistDaySummary,
    PrepStepState,
    TimetableWeekPrepChecklist,
  } from '$lib/types';
  import { formatAssetBadgeLabel, getOfficeFormatMeta } from '$lib/utils/assetDisplay';
  import { formatDayPrepPill, formatRemainingPrepCounts } from '$lib/utils/prepDisplay';
  import { formatDayHeaderDate, formatWeekDateRange } from '$lib/utils/timetableDate';
  import OfficeFormatIcon from './OfficeFormatIcon.svelte';

  export interface WeekStepMutationResult {
    ok: boolean;
    error?: string | null;
  }

  interface Props {
    checklist: TimetableWeekPrepChecklist;
    weekDateRangeLabel?: string;
    scope: 'all' | 'unscheduled' | number;
    statusFilter: 'remaining' | 'all';
    focusedAssetId?: string | null;
    errorMessage?: string | null;
    onDismissError?: () => void;
    onChangeScope: (scope: 'all' | 'unscheduled' | number) => void;
    onChangeStatusFilter: (filter: 'remaining' | 'all') => void;
    onToggleStep: (assetId: string, step: string) => Promise<void>;
    onMarkAllStepsDone: (assetId: string, steps: string[]) => Promise<void>;
    onUpdateWeekSteps: (
      assetId: string,
      options: { addSteps?: string[]; removeSteps?: string[] }
    ) => Promise<WeekStepMutationResult>;
    onToggleAlreadyMade: (assetId: string, alreadyMade: boolean) => Promise<void>;
    onInspectAsset: (assetId: string) => void;
    onPrintDay: (weekday: number) => void;
    onPrintUnscheduled: () => void;
    onPrintWeek: () => void;
    weeklyPropsCount?: number;
    onOpenWeeklyProps?: () => void;
    onClose: () => void;
  }

  let {
    checklist,
    weekDateRangeLabel = '',
    scope,
    statusFilter,
    focusedAssetId = null,
    errorMessage = null,
    onDismissError,
    onChangeScope,
    onChangeStatusFilter,
    onToggleStep,
    onMarkAllStepsDone,
    onUpdateWeekSteps,
    onToggleAlreadyMade,
    onInspectAsset,
    onPrintDay,
    onPrintUnscheduled,
    onPrintWeek,
    weeklyPropsCount = 0,
    onOpenWeeklyProps,
    onClose,
  }: Props = $props();

  const FOCUS_RING =
    'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50';

  const BUILTIN_LABELS: Record<string, string> = {
    print: 'Print',
    laminate: 'Laminate',
    cut: 'Cut',
  };

  const BUILTIN_STEP_ORDER: Record<string, number> = {
    print: 0,
    laminate: 1,
    cut: 2,
  };

  function formatStepLabel(step: string): string {
    return BUILTIN_LABELS[step.toLocaleLowerCase()] ?? step;
  }

  function stepGraceKey(assetId: string, step: string): string {
    return `${assetId}:${step.toLocaleLowerCase()}`;
  }

  function isStepDone(item: PrepChecklistAssetItem, step: PrepStepState): boolean {
    return step.isCompleted || step.satisfiedByAlreadyMade || item.alreadyMade;
  }

  let drawerEl = $state<HTMLElement | null>(null);
  let groupBy = $state<'day' | 'step'>('day');
  let addingStepRowKey = $state<string | null>(null);
  let customizingRowKey = $state<string | null>(null);
  let weekStepDraft = $state('');
  let weekStepError = $state<string | null>(null);
  let busyAssetKeys = $state<Record<string, boolean>>({});
  let recentlyDoneAssetIds = $state<Record<string, true>>({});
  let pendingGraceAssetIds = $state<Record<string, true>>({});
  let recentlyDoneStepKeys = $state<Record<string, true>>({});
  let pendingGraceStepKeys = $state<Record<string, true>>({});
  let lastWeekStart = $state<string | null>(null);
  let lastScope = $state<'all' | 'unscheduled' | number | null>(null);
  let lastStatusFilter = $state<'remaining' | 'all' | null>(null);

  function setGroupBy(next: 'day' | 'step') {
    if (groupBy === next) {
      return;
    }
    groupBy = next;
    addingStepRowKey = null;
    customizingRowKey = null;
    weekStepDraft = '';
    weekStepError = null;
  }

  $effect(() => {
    if (checklist.weekStartDate !== lastWeekStart) {
      lastWeekStart = checklist.weekStartDate;
      addingStepRowKey = null;
      customizingRowKey = null;
      weekStepDraft = '';
      weekStepError = null;
      recentlyDoneAssetIds = {};
      pendingGraceAssetIds = {};
      recentlyDoneStepKeys = {};
      pendingGraceStepKeys = {};
    }
  });

  $effect(() => {
    if (lastScope !== null && scope !== lastScope) {
      addingStepRowKey = null;
      customizingRowKey = null;
      weekStepDraft = '';
      weekStepError = null;
      recentlyDoneAssetIds = {};
      pendingGraceAssetIds = {};
      recentlyDoneStepKeys = {};
      pendingGraceStepKeys = {};
    }
    lastScope = scope;
  });

  $effect(() => {
    if (lastStatusFilter !== null && statusFilter !== lastStatusFilter) {
      recentlyDoneAssetIds = {};
      pendingGraceAssetIds = {};
      recentlyDoneStepKeys = {};
      pendingGraceStepKeys = {};
    }
    lastStatusFilter = statusFilter;
  });

  const assetsById = $derived.by((): Map<string, PrepChecklistAssetItem> => {
    const map = new Map<string, PrepChecklistAssetItem>();
    for (const item of checklist.items) {
      map.set(item.assetId, item);
    }
    return map;
  });

  // Drop items & steps from the muted "Done just now" grace state if they become incomplete again (e.g. via Undo)
  $effect(() => {
    const ids = Object.keys(recentlyDoneAssetIds);
    if (ids.length > 0) {
      let changed = false;
      const next: Record<string, true> = {};
      for (const id of ids) {
        const current = assetsById.get(id);
        if (current && current.isReady) {
          next[id] = true;
        } else {
          changed = true;
        }
      }
      if (changed) {
        recentlyDoneAssetIds = next;
      }
    }

    const stepKeys = Object.keys(recentlyDoneStepKeys);
    if (stepKeys.length > 0) {
      let changed = false;
      const nextSteps: Record<string, true> = {};
      for (const key of stepKeys) {
        const sepIdx = key.indexOf(':');
        if (sepIdx <= 0) {
          changed = true;
          continue;
        }
        const assetId = key.slice(0, sepIdx);
        const stepLower = key.slice(sepIdx + 1);
        const current = assetsById.get(assetId);
        const stepState = current?.steps.find(
          (s) => s.step.toLocaleLowerCase() === stepLower
        );
        if (current && stepState && isStepDone(current, stepState)) {
          nextSteps[key] = true;
        } else {
          changed = true;
        }
      }
      if (changed) {
        recentlyDoneStepKeys = nextSteps;
      }
    }
  });

  const activeDays = $derived(checklist.days.filter((day) => !day.isDayOff));

  const effectiveScope = $derived.by((): 'all' | 'unscheduled' | number => {
    if (scope === 'unscheduled') {
      return checklist.unscheduledAssetIds.length > 0 ? 'unscheduled' : 'all';
    }
    if (typeof scope === 'number') {
      return activeDays.some((day) => day.weekday === scope) ? scope : 'all';
    }
    return 'all';
  });

  const selectedDaySummary = $derived(
    typeof effectiveScope === 'number'
      ? (activeDays.find((day) => day.weekday === effectiveScope) ?? null)
      : null
  );

  const visibleDays = $derived.by((): PrepChecklistDaySummary[] => {
    if (effectiveScope === 'unscheduled') {
      return [];
    }
    if (typeof effectiveScope === 'number') {
      return activeDays.filter((day) => day.weekday === effectiveScope);
    }
    return activeDays.filter((day) => day.assetIds.length > 0);
  });

  const showUnscheduledSection = $derived(
    (effectiveScope === 'all' || effectiveScope === 'unscheduled') &&
      checklist.unscheduledAssetIds.length > 0
  );

  function isItemInGraceState(item: PrepChecklistAssetItem): boolean {
    return (
      statusFilter === 'remaining' &&
      item.isReady &&
      (Boolean(recentlyDoneAssetIds[item.assetId]) || Boolean(pendingGraceAssetIds[item.assetId]))
    );
  }

  function isStepInGraceState(item: PrepChecklistAssetItem, step: PrepStepState): boolean {
    if (statusFilter !== 'remaining' || !isStepDone(item, step)) {
      return false;
    }
    const key = stepGraceKey(item.assetId, step.step);
    return (
      Boolean(recentlyDoneStepKeys[key]) ||
      Boolean(pendingGraceStepKeys[key]) ||
      Boolean(recentlyDoneAssetIds[item.assetId]) ||
      Boolean(pendingGraceAssetIds[item.assetId])
    );
  }

  function filterItems(assetIds: string[]): PrepChecklistAssetItem[] {
    const result: PrepChecklistAssetItem[] = [];
    for (const id of assetIds) {
      const item = assetsById.get(id);
      if (!item) {
        continue;
      }
      if (
        statusFilter === 'all' ||
        !item.isReady ||
        focusedAssetId === item.assetId ||
        isItemInGraceState(item)
      ) {
        result.push(item);
      }
    }
    return result;
  }

  const activeDaysByAssetId = $derived.by(() => {
    const map = new Map<string, PrepChecklistDaySummary[]>();
    for (const day of activeDays) {
      for (const id of day.assetIds) {
        let list = map.get(id);
        if (!list) {
          list = [];
          map.set(id, list);
        }
        list.push(day);
      }
    }
    return map;
  });

  function getAlsoDayLabels(assetId: string, currentWeekday: number): string[] {
    const days = activeDaysByAssetId.get(assetId);
    if (!days || days.length <= 1) {
      return [];
    }
    return days
      .filter((day) => day.weekday !== currentWeekday)
      .map((day) => day.dayName.slice(0, 3));
  }

  interface VisibleDaySection {
    day: PrepChecklistDaySummary;
    items: PrepChecklistAssetItem[];
    onlyRepeatedFromEarlierDays: boolean;
    allDayAssetsRepeated: boolean;
  }

  const visibleDaySections = $derived.by((): VisibleDaySection[] => {
    if (typeof effectiveScope === 'number') {
      return visibleDays.map((day) => ({
        day,
        items: filterItems(day.assetIds),
        onlyRepeatedFromEarlierDays: false,
        allDayAssetsRepeated: false,
      }));
    }

    const seenAssetIds = new Set<string>();
    const sections: VisibleDaySection[] = [];
    for (const day of visibleDays) {
      const filteredForDay = filterItems(day.assetIds);
      const dedupedItems: PrepChecklistAssetItem[] = [];
      let repeatedCount = 0;
      for (const item of filteredForDay) {
        if (seenAssetIds.has(item.assetId)) {
          repeatedCount += 1;
        } else {
          seenAssetIds.add(item.assetId);
          dedupedItems.push(item);
        }
      }
      const onlyRepeatedFromEarlierDays = dedupedItems.length === 0 && repeatedCount > 0;
      if (dedupedItems.length > 0 || onlyRepeatedFromEarlierDays) {
        sections.push({
          day,
          items: dedupedItems,
          onlyRepeatedFromEarlierDays,
          allDayAssetsRepeated: repeatedCount >= day.assetIds.length,
        });
      }
    }
    return sections;
  });

  const visibleUnscheduledItems = $derived(
    showUnscheduledSection ? filterItems(checklist.unscheduledAssetIds) : []
  );

  const scopedAssets = $derived.by((): PrepChecklistAssetItem[] => {
    const seen = new Set<string>();
    const result: PrepChecklistAssetItem[] = [];
    const collect = (id: string) => {
      if (seen.has(id)) {
        return;
      }
      seen.add(id);
      const item = assetsById.get(id);
      if (item) {
        result.push(item);
      }
    };
    for (const day of visibleDays) {
      for (const id of day.assetIds) {
        collect(id);
      }
    }
    if (showUnscheduledSection) {
      for (const id of checklist.unscheduledAssetIds) {
        collect(id);
      }
    }
    return result;
  });

  interface StepGroupSection {
    key: string;
    label: string;
    totalCount: number;
    remainingCount: number;
    items: Array<{ item: PrepChecklistAssetItem; step: PrepStepState }>;
  }

  const visibleStepGroups = $derived.by((): StepGroupSection[] => {
    const groupsByKey = new Map<string, StepGroupSection>();
    for (const item of scopedAssets) {
      for (const step of item.steps) {
        const key = step.step.toLocaleLowerCase();
        let group = groupsByKey.get(key);
        if (!group) {
          group = {
            key,
            label: formatStepLabel(step.step),
            totalCount: 0,
            remainingCount: 0,
            items: [],
          };
          groupsByKey.set(key, group);
        }
        group.totalCount += 1;
        const done = isStepDone(item, step);
        if (!done) {
          group.remainingCount += 1;
        }
        if (
          statusFilter === 'all' ||
          !done ||
          focusedAssetId === item.assetId ||
          isStepInGraceState(item, step)
        ) {
          group.items.push({ item, step });
        }
      }
    }
    return Array.from(groupsByKey.values())
      .filter((group) => group.items.length > 0)
      .sort((a, b) => {
        const rankA = BUILTIN_STEP_ORDER[a.key] ?? 3;
        const rankB = BUILTIN_STEP_ORDER[b.key] ?? 3;
        if (rankA !== rankB) {
          return rankA - rankB;
        }
        return a.label.localeCompare(b.label, undefined, { sensitivity: 'base' });
      });
  });

  const visibleStepLessItems = $derived.by((): PrepChecklistAssetItem[] =>
    scopedAssets.filter(
      (item) =>
        item.steps.length === 0 &&
        (statusFilter === 'all' ||
          focusedAssetId === item.assetId ||
          isItemInGraceState(item))
    )
  );

  const visibleRecentlyDoneCount = $derived.by(() => {
    if (statusFilter !== 'remaining') {
      return 0;
    }
    const seen = new Set<string>();
    if (groupBy === 'step') {
      for (const group of visibleStepGroups) {
        for (const entry of group.items) {
          if (isStepInGraceState(entry.item, entry.step)) {
            seen.add(entry.item.assetId);
          }
        }
      }
      for (const item of visibleStepLessItems) {
        if (isItemInGraceState(item)) {
          seen.add(item.assetId);
        }
      }
      return seen.size;
    }
    for (const section of visibleDaySections) {
      for (const item of section.items) {
        if (isItemInGraceState(item)) {
          seen.add(item.assetId);
        }
      }
    }
    for (const item of visibleUnscheduledItems) {
      if (isItemInGraceState(item)) {
        seen.add(item.assetId);
      }
    }
    return seen.size;
  });

  const hasAnyVisibleRows = $derived(
    groupBy === 'step'
      ? visibleStepGroups.length > 0 || visibleStepLessItems.length > 0
      : visibleDaySections.some((section) => section.items.length > 0) ||
        visibleUnscheduledItems.length > 0
  );

  const isSingleDayReadyView = $derived(
    groupBy === 'day' &&
      typeof effectiveScope === 'number' &&
      selectedDaySummary !== null &&
      selectedDaySummary.totalAssets > 0 &&
      selectedDaySummary.isReady &&
      statusFilter === 'remaining' &&
      visibleDaySections.length === 1 &&
      visibleDaySections[0].items.length === 0
  );

  const activeWeekRangeLabel = $derived.by(() => {
    if (weekDateRangeLabel && weekDateRangeLabel.trim().length > 0) {
      return weekDateRangeLabel;
    }
    if (checklist.days.length > 0) {
      return formatWeekDateRange(
        checklist.days[0].date,
        checklist.days[checklist.days.length - 1].date
      );
    }
    return formatWeekDateRange(checklist.weekStartDate);
  });

  const clampedReadyAssets = $derived(
    Math.max(0, Math.min(checklist.readyAssets, checklist.totalAssets))
  );

  const readinessPercent = $derived(
    checklist.totalAssets > 0
      ? Math.round((clampedReadyAssets / checklist.totalAssets) * 100)
      : 0
  );

  const isAllAssetsReady = $derived(
    checklist.totalAssets > 0 && clampedReadyAssets >= checklist.totalAssets
  );

  const weekSummaryLabel = $derived.by(() => {
    if (checklist.totalAssets === 0) {
      return 'No printable Assets';
    }
    if (checklist.isWeekReady) {
      return 'Ready';
    }
    return (
      formatRemainingPrepCounts(
        checklist.remainingPrintCount,
        checklist.remainingOtherPrepCount
      ) || `${checklist.remainingTotalCount} to prep`
    );
  });

  const unscheduledPill = $derived.by(() => {
    if (checklist.totalUnscheduledAssets === 0) {
      return null;
    }
    if (checklist.remainingUnscheduledTotalCount === 0) {
      return { label: 'Ready', isReady: true };
    }
    const label =
      formatRemainingPrepCounts(
        checklist.remainingUnscheduledPrintCount,
        checklist.remainingUnscheduledOtherPrepCount
      ) || `${checklist.remainingUnscheduledTotalCount} to prep`;
    return { label, isReady: false };
  });

  function formatDayScopeLabel(day: PrepChecklistDaySummary): string {
    if (day.totalAssets === 0) {
      return `${day.dayName} — No printable Assets`;
    }
    if (day.remainingTotalCount === 0) {
      return `${day.dayName} — Ready`;
    }
    const unit = day.remainingTotalCount === 1 ? 'Prep Step' : 'Prep Steps';
    return `${day.dayName} — ${day.remainingTotalCount} ${unit} remaining`;
  }

  const unscheduledScopeLabel = $derived.by(() => {
    if (checklist.remainingUnscheduledTotalCount === 0) {
      return 'Unscheduled Tray — Ready';
    }
    const unit = checklist.remainingUnscheduledTotalCount === 1 ? 'Prep Step' : 'Prep Steps';
    return `Unscheduled Tray — ${checklist.remainingUnscheduledTotalCount} ${unit} remaining`;
  });

  function formatItemContextHint(
    item: PrepChecklistAssetItem,
    options?: { includeSingleDay?: boolean; suppressDays?: boolean }
  ): string | null {
    const sources = Array.from(
      new Set(
        item.placements
          .filter((ref) => ref.sourceKind !== 'asset')
          .map((ref) => ref.sourceTitle)
      )
    );
    const dayLabels = Array.from(
      new Set(
        item.placements
          .map((ref) => ref.dayName?.slice(0, 3) ?? null)
          .filter((label): label is string => Boolean(label))
      )
    );
    const hasUnscheduled = item.placements.some((ref) => ref.weekday == null);
    const parts: string[] = [];
    if (!options?.suppressDays) {
      if (options?.includeSingleDay) {
        if (dayLabels.length > 0) {
          const suffix = hasUnscheduled ? ', Unscheduled' : '';
          parts.push(`Used ${dayLabels.join(', ')}${suffix}`);
        } else if (hasUnscheduled) {
          parts.push('Unscheduled Tray');
        }
      } else if (dayLabels.length > 1) {
        parts.push(`Used ${dayLabels.join(', ')}`);
      }
    }
    if (sources.length > 0) {
      const shown = sources.slice(0, 2).join(', ');
      const extra = sources.length > 2 ? ` +${sources.length - 2}` : '';
      parts.push(`via ${shown}${extra}`);
    }
    return parts.length > 0 ? parts.join(' · ') : null;
  }

  async function runAssetAction(key: string, fn: () => Promise<void>) {
    if (busyAssetKeys[key]) {
      return;
    }
    busyAssetKeys = { ...busyAssetKeys, [key]: true };
    try {
      await fn();
    } finally {
      const next = { ...busyAssetKeys };
      delete next[key];
      busyAssetKeys = next;
    }
  }

  async function runWithGraceState(
    assetId: string,
    wasReady: boolean,
    action: () => Promise<boolean>,
    incompleteStepsToTrack: string[] = []
  ) {
    const trackAssetGrace = statusFilter === 'remaining' && !wasReady;
    const trackedStepEntries =
      statusFilter === 'remaining'
        ? incompleteStepsToTrack.map((step) => ({
            stepLower: step.toLocaleLowerCase(),
            key: stepGraceKey(assetId, step),
          }))
        : [];

    if (trackAssetGrace) {
      pendingGraceAssetIds = { ...pendingGraceAssetIds, [assetId]: true };
    }
    if (trackedStepEntries.length > 0) {
      const nextPending = { ...pendingGraceStepKeys };
      for (const entry of trackedStepEntries) {
        nextPending[entry.key] = true;
      }
      pendingGraceStepKeys = nextPending;
    }

    try {
      const succeeded = await action();
      if (succeeded && statusFilter === 'remaining') {
        const updated = assetsById.get(assetId);
        if (trackAssetGrace && updated?.isReady) {
          recentlyDoneAssetIds = { ...recentlyDoneAssetIds, [assetId]: true };
        }
        if (trackedStepEntries.length > 0 && updated) {
          let addedAny = false;
          const nextRecentSteps = { ...recentlyDoneStepKeys };
          for (const entry of trackedStepEntries) {
            const matched = updated.steps.find(
              (s) => s.step.toLocaleLowerCase() === entry.stepLower
            );
            if (matched && isStepDone(updated, matched)) {
              nextRecentSteps[entry.key] = true;
              addedAny = true;
            }
          }
          if (addedAny) {
            recentlyDoneStepKeys = nextRecentSteps;
          }
        }
      }
    } finally {
      if (trackAssetGrace && pendingGraceAssetIds[assetId]) {
        const next = { ...pendingGraceAssetIds };
        delete next[assetId];
        pendingGraceAssetIds = next;
      }
      if (trackedStepEntries.length > 0) {
        const nextPending = { ...pendingGraceStepKeys };
        let changed = false;
        for (const entry of trackedStepEntries) {
          if (nextPending[entry.key]) {
            delete nextPending[entry.key];
            changed = true;
          }
        }
        if (changed) {
          pendingGraceStepKeys = nextPending;
        }
      }
    }
  }

  async function handleToggleStep(item: PrepChecklistAssetItem, step: string) {
    const wasReady = item.isReady;
    const currentStep = item.steps.find(
      (s) => s.step.toLocaleLowerCase() === step.toLocaleLowerCase()
    );
    const wasStepIncomplete = currentStep ? !isStepDone(item, currentStep) : false;
    await runAssetAction(`step:${item.assetId}:${step}`, async () => {
      await runWithGraceState(
        item.assetId,
        wasReady,
        async () => {
          await onToggleStep(item.assetId, step);
          return true;
        },
        wasStepIncomplete ? [step] : []
      );
    });
  }

  async function handleMarkAllStepsDone(item: PrepChecklistAssetItem, stepsToComplete: string[]) {
    if (stepsToComplete.length === 0) {
      return;
    }
    const wasReady = item.isReady;
    await runAssetAction(`mark-all:${item.assetId}`, async () => {
      await runWithGraceState(
        item.assetId,
        wasReady,
        async () => {
          await onMarkAllStepsDone(item.assetId, stepsToComplete);
          return true;
        },
        stepsToComplete
      );
    });
  }

  async function handleToggleAlreadyMade(item: PrepChecklistAssetItem, rowKey: string) {
    const wasReady = item.isReady;
    const incompleteSteps = !item.alreadyMade
      ? item.steps.filter((s) => !isStepDone(item, s)).map((s) => s.step)
      : [];
    await runAssetAction(`already:${item.assetId}`, async () => {
      await runWithGraceState(
        item.assetId,
        wasReady,
        async () => {
          await onToggleAlreadyMade(item.assetId, !item.alreadyMade);
          const updated = assetsById.get(item.assetId);
          if (updated?.alreadyMade && customizingRowKey === rowKey) {
            customizingRowKey = null;
          }
          return true;
        },
        incompleteSteps
      );
    });
  }

  async function handleRemoveWeekStep(item: PrepChecklistAssetItem, step: string) {
    const wasReady = item.isReady;
    await runAssetAction(`step:${item.assetId}:${step}`, async () => {
      await runWithGraceState(item.assetId, wasReady, async () => {
        const result = await onUpdateWeekSteps(item.assetId, { removeSteps: [step] });
        return result.ok;
      });
    });
  }

  async function handleRestoreDefaultStep(item: PrepChecklistAssetItem, removedStep: string) {
    await runAssetAction(`restore:${item.assetId}:${removedStep}`, async () => {
      await onUpdateWeekSteps(item.assetId, { addSteps: [removedStep] });
    });
  }

  let restoringAddStepFocus = false;

  function focusOnMount(node: HTMLInputElement) {
    if (node.isConnected) {
      node.focus({ preventScroll: true });
    }
  }

  function openAddWeekStepForm(rowKey: string) {
    addingStepRowKey = rowKey;
    weekStepDraft = '';
    weekStepError = null;
  }

  function findRowByKey(rowKey: string): HTMLElement | null {
    if (!drawerEl) {
      return null;
    }
    const rows = drawerEl.querySelectorAll<HTMLElement>('[data-testid="prep-asset-row"]');
    for (const row of rows) {
      if (row.getAttribute('data-row-key') === rowKey) {
        return row;
      }
    }
    return null;
  }

  async function restoreFocusToAddWeekStep(rowKey: string, fallbackAssetId?: string) {
    restoringAddStepFocus = true;
    try {
      await tick();
      if (!drawerEl || !drawerEl.isConnected) {
        return;
      }
      const row =
        findRowByKey(rowKey) ?? (fallbackAssetId ? findRowByAssetId(fallbackAssetId) : null);
      if (row && row.isConnected) {
        const addBtn = row.querySelector<HTMLElement>('[data-testid="prep-add-week-step-btn"]');
        if (addBtn && addBtn.isConnected) {
          addBtn.focus({ preventScroll: true });
          return;
        }
        row.focus({ preventScroll: true });
        return;
      }
      drawerEl.focus({ preventScroll: true });
    } finally {
      restoringAddStepFocus = false;
    }
  }

  function closeAddWeekStepForm(rowKey: string, fallbackAssetId?: string) {
    addingStepRowKey = null;
    weekStepDraft = '';
    weekStepError = null;
    void restoreFocusToAddWeekStep(rowKey, fallbackAssetId);
  }

  async function handleSubmitWeekStep(assetId: string, rowKey: string, event: Event) {
    event.preventDefault();
    const trimmed = weekStepDraft.trim().replace(/\s+/g, ' ');
    if (!trimmed) {
      weekStepError = 'Enter a Prep Step label.';
      return;
    }
    if (trimmed.length > 80) {
      weekStepError = 'Prep Step label must be 80 characters or fewer.';
      return;
    }
    const currentItem = assetsById.get(assetId);
    const normalizedLower = trimmed.toLocaleLowerCase();
    const isDuplicate = (currentItem?.steps ?? []).some(
      (step) =>
        step.step.toLocaleLowerCase() === normalizedLower ||
        step.label.toLocaleLowerCase() === normalizedLower
    );
    if (isDuplicate) {
      weekStepError = `"${trimmed}" is already in this week's Prep Steps.`;
      return;
    }
    weekStepError = null;
    await runAssetAction(`week-step:${assetId}`, async () => {
      try {
        const result = await onUpdateWeekSteps(assetId, { addSteps: [trimmed] });
        if (result.ok) {
          restoringAddStepFocus = true;
          weekStepDraft = '';
          addingStepRowKey = null;
          void restoreFocusToAddWeekStep(rowKey, assetId);
        } else {
          weekStepError =
            result.error || errorMessage || 'Could not add Prep Step. Please try again.';
        }
      } catch (err) {
        weekStepError =
          err instanceof Error
            ? err.message
            : errorMessage || 'Could not add Prep Step. Please try again.';
      }
    });
  }

  function findRowByAssetId(assetId: string): HTMLElement | null {
    if (!drawerEl) {
      return null;
    }
    const rows = drawerEl.querySelectorAll<HTMLElement>('[data-testid="prep-asset-row"]');
    for (const row of rows) {
      if (row.getAttribute('data-asset-id') === assetId) {
        return row;
      }
    }
    return null;
  }

  function focusFirstInteractiveIn(container: HTMLElement): boolean {
    const focusable = container.querySelector<HTMLElement>(
      'button:not([disabled]), input:not([disabled]):not([type="hidden"]), [tabindex]:not([tabindex="-1"])'
    );
    if (focusable) {
      focusable.focus({ preventScroll: true });
      return true;
    }
    return false;
  }

  function focusNextDrawerTarget(preferredAssetIds: string[] = []) {
    if (!drawerEl || !drawerEl.isConnected) {
      return;
    }
    if (typeof document !== 'undefined' && document.querySelector('[role="dialog"]') !== null) {
      return;
    }
    for (const assetId of preferredAssetIds) {
      const row = findRowByAssetId(assetId);
      if (row && focusFirstInteractiveIn(row)) {
        return;
      }
    }
    const firstRow = drawerEl.querySelector<HTMLElement>('[data-testid="prep-asset-row"]');
    if (firstRow && focusFirstInteractiveIn(firstRow)) {
      return;
    }
    const allReadySection = drawerEl.querySelector<HTMLElement>(
      '[data-testid="prep-drawer-all-ready"], [data-testid="prep-day-ready-card"]'
    );
    if (allReadySection && focusFirstInteractiveIn(allReadySection)) {
      return;
    }
    drawerEl.focus({ preventScroll: true });
  }

  export function focusDrawer() {
    if (!drawerEl || !drawerEl.isConnected) {
      return;
    }
    if (typeof document !== 'undefined' && document.querySelector('[role="dialog"]') !== null) {
      return;
    }
    if (typeof document !== 'undefined' && drawerEl.contains(document.activeElement)) {
      return;
    }
    drawerEl.focus({ preventScroll: true });
  }

  export function dismissActiveSubmode(): boolean {
    if (addingStepRowKey !== null) {
      closeAddWeekStepForm(addingStepRowKey);
      return true;
    }
    if (customizingRowKey !== null) {
      customizingRowKey = null;
      return true;
    }
    return false;
  }

  onMount(() => {
    void tick().then(() => {
      focusDrawer();
    });
  });

  // F6: Scroll focusedAssetId row into view when focusedAssetId or drawer view/scope changes
  $effect(() => {
    const targetAssetId = focusedAssetId;
    void effectiveScope;
    void groupBy;
    void statusFilter;
    const container = drawerEl;

    if (!targetAssetId || !container) {
      return;
    }

    let cancelled = false;
    void tick().then(() => {
      if (cancelled || !container.isConnected) {
        return;
      }
      const row = findRowByAssetId(targetAssetId);
      if (row && typeof row.scrollIntoView === 'function') {
        const prefersReducedMotion =
          typeof window !== 'undefined' &&
          typeof window.matchMedia === 'function' &&
          window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        row.scrollIntoView({
          behavior: prefersReducedMotion ? 'auto' : 'smooth',
          block: 'nearest',
        });
      }
    });

    return () => {
      cancelled = true;
    };
  });

  let pendingFocusRecoveryIds: string[] | null = null;

  $effect.pre(() => {
    void visibleDaySections;
    void visibleUnscheduledItems;
    void visibleStepGroups;
    void visibleStepLessItems;

    if (!drawerEl || typeof document === 'undefined') {
      pendingFocusRecoveryIds = null;
      return;
    }
    const active = document.activeElement;
    if (!(active instanceof HTMLElement) || !drawerEl.contains(active)) {
      pendingFocusRecoveryIds = null;
      return;
    }
    const activeRow = active.closest<HTMLElement>('[data-testid="prep-asset-row"]');
    if (!activeRow) {
      pendingFocusRecoveryIds = null;
      return;
    }
    const rows = Array.from(
      drawerEl.querySelectorAll<HTMLElement>('[data-testid="prep-asset-row"]')
    );
    const idx = rows.indexOf(activeRow);
    if (idx < 0) {
      pendingFocusRecoveryIds = null;
      return;
    }
    const preferred: string[] = [];
    for (let i = idx + 1; i < rows.length; i += 1) {
      const id = rows[i].getAttribute('data-asset-id');
      if (id && !preferred.includes(id)) {
        preferred.push(id);
      }
    }
    for (let i = idx - 1; i >= 0; i -= 1) {
      const id = rows[i].getAttribute('data-asset-id');
      if (id && !preferred.includes(id)) {
        preferred.push(id);
      }
    }
    pendingFocusRecoveryIds = preferred;
  });

  $effect(() => {
    void visibleDaySections;
    void visibleUnscheduledItems;
    void visibleStepGroups;
    void visibleStepLessItems;

    if (pendingFocusRecoveryIds === null) {
      return;
    }
    const preferred = pendingFocusRecoveryIds;
    pendingFocusRecoveryIds = null;

    if (restoringAddStepFocus || !drawerEl || !drawerEl.isConnected || typeof document === 'undefined') {
      return;
    }
    const active = document.activeElement;
    const focusLost =
      active === null ||
      active === document.body ||
      active === document.documentElement ||
      !active.isConnected;
    if (focusLost) {
      focusNextDrawerTarget(preferred);
    }
  });

  async function handleClearDone() {
    recentlyDoneAssetIds = {};
    recentlyDoneStepKeys = {};
    await tick();
    focusNextDrawerTarget();
  }

  function handleDrawerKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented) {
      return;
    }
    if (event.key === 'Escape') {
      if (addingStepRowKey !== null) {
        event.preventDefault();
        event.stopPropagation();
        closeAddWeekStepForm(addingStepRowKey);
        return;
      }
      if (customizingRowKey !== null) {
        const rowEl = (event.target as HTMLElement | null)?.closest<HTMLElement>(
          '[data-testid="prep-asset-row"]'
        );
        event.preventDefault();
        event.stopPropagation();
        customizingRowKey = null;
        void tick().then(() => {
          if (
            typeof document !== 'undefined' &&
            (document.activeElement === document.body ||
              document.activeElement === null ||
              !document.activeElement.isConnected)
          ) {
            const customizeBtn = rowEl?.querySelector<HTMLElement>(
              '[data-testid="prep-customize-steps-btn"]'
            );
            if (customizeBtn && customizeBtn.isConnected) {
              customizeBtn.focus({ preventScroll: true });
            } else if (drawerEl && drawerEl.isConnected) {
              drawerEl.focus({ preventScroll: true });
            }
          }
        });
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }
</script>

{#snippet assetChecklistRow(
  item: PrepChecklistAssetItem,
  sectionKey: string,
  highlightStepKey: string | null = null,
  alsoDayLabels: string[] = []
)}
  {@const contextHint = formatItemContextHint(item, {
    includeSingleDay: highlightStepKey !== null || sectionKey === 'stepless',
    suppressDays: alsoDayLabels.length > 0,
  })}
  {@const isFocused = focusedAssetId === item.assetId}
  {@const rowKey = `${sectionKey}:${item.assetId}`}
  {@const isAddingStep = addingStepRowKey === rowKey}
  {@const removedDefaultSteps = item.removedDefaultSteps ?? []}
  {@const isSkippedForWeek =
    item.steps.length === 0 &&
    removedDefaultSteps.length > 0 &&
    !item.alreadyMade &&
    !item.prepNoPrepNeeded}
  {@const activeHighlightStep = highlightStepKey
    ? (item.steps.find((s) => s.step.toLocaleLowerCase() === highlightStepKey) ?? null)
    : null}
  {@const isRecentlyDone = activeHighlightStep
    ? isStepInGraceState(item, activeHighlightStep)
    : isItemInGraceState(item)}
  {@const isCustomizing = customizingRowKey === rowKey && !item.alreadyMade && !item.prepNoPrepNeeded}
  {@const remainingSteps = item.steps.filter((s) => !s.isCompleted && !s.satisfiedByAlreadyMade)}
  {@const canMarkAllDone =
    !item.alreadyMade && !item.prepNoPrepNeeded && remainingSteps.length >= 2}
  {@const alreadyMadeBusy = Boolean(busyAssetKeys[`already:${item.assetId}`])}
  {@const isMarkingAllDone = Boolean(busyAssetKeys[`mark-all:${item.assetId}`])}
  {@const isAddingWeekStepBusy = Boolean(busyAssetKeys[`week-step:${item.assetId}`])}
  {@const officeMeta = getOfficeFormatMeta(item)}
  {@const fileBadgeLabel = formatAssetBadgeLabel(item, { imageLabel: 'IMG' })}
  {@const displayedSteps = activeHighlightStep
    ? [
        activeHighlightStep,
        ...item.steps.filter((s) => s.step.toLocaleLowerCase() !== highlightStepKey),
      ]
    : item.steps}
  <div
    tabindex="-1"
    data-testid="prep-asset-row"
    data-row-key={rowKey}
    data-asset-id={item.assetId}
    data-ready={item.isReady ? 'true' : 'false'}
    data-recently-done={isRecentlyDone ? 'true' : 'false'}
    data-skipped-for-week={isSkippedForWeek ? 'true' : 'false'}
    class="rounded-xl border p-3 transition focus:outline-none {isFocused
      ? 'border-emerald-400 bg-emerald-50/30 ring-2 ring-emerald-200/70'
      : isSkippedForWeek
        ? 'border-slate-200 bg-slate-50/80'
        : isRecentlyDone
          ? 'border-slate-200/80 bg-slate-50/70 opacity-85'
          : item.isReady
            ? 'border-slate-200/70 bg-slate-50/50'
            : 'border-slate-200 bg-white shadow-2xs'}"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="min-w-0 flex-1">
        <div class="flex flex-wrap items-center gap-1.5">
          <div class="flex min-w-0 items-center gap-1">
            <span
              data-testid="prep-row-kind-icon"
              data-file-kind={officeMeta ? officeMeta.format : item.kind}
              class="inline-flex shrink-0 items-center"
              aria-hidden="true"
            >
              {#if item.kind === 'pdf'}
                <FileText class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.kind === 'image'}
                <Image class="h-3.5 w-3.5 text-sky-600" />
              {:else if item.kind === 'office' && officeMeta}
                <OfficeFormatIcon format={officeMeta.format} class="h-3.5 w-3.5 text-sky-600" />
              {:else}
                <File class="h-3.5 w-3.5 text-sky-600" />
              {/if}
            </span>
            <button
              type="button"
              onclick={() => onInspectAsset(item.assetId)}
              title="Edit default Prep Steps & Print Settings for {item.title}"
              class="min-h-6 cursor-pointer truncate rounded text-left text-xs font-semibold underline-offset-2 transition hover:text-emerald-800 hover:underline {FOCUS_RING} {item.isReady
                ? 'text-slate-600'
                : 'text-slate-900'}"
            >
              {item.title}
            </button>
            <button
              type="button"
              data-testid="prep-inspect-asset-btn"
              title="Edit default Prep Steps & Print Settings"
              aria-label="Edit default Prep Steps for {item.title}"
              onclick={() => onInspectAsset(item.assetId)}
              class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-emerald-800 {FOCUS_RING}"
            >
              <ExternalLink class="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
          <span
            data-testid="prep-row-kind-badge"
            class="shrink-0 rounded px-1.5 py-0.5 text-[11px] font-semibold uppercase {officeMeta
              ? officeMeta.pillClasses
              : 'bg-slate-100 text-slate-600'}"
          >
            {fileBadgeLabel}
          </span>
          {#if alsoDayLabels.length > 0}
            <span
              data-testid="prep-row-also-days-badge"
              title="Also scheduled on {alsoDayLabels.join(', ')}"
              class="inline-flex shrink-0 items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
            >
              Also {alsoDayLabels.join(', ')}
            </span>
          {/if}
          {#if isSkippedForWeek}
            <span
              data-testid="prep-row-skipped-pill"
              class="inline-flex shrink-0 items-center rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
            >
              Skipped for week
            </span>
          {:else if isRecentlyDone}
            <span
              data-testid="prep-row-done-just-now-pill"
              class="inline-flex shrink-0 items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600 ring-1 ring-slate-200/80"
            >
              <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
              <span>Done just now</span>
            </span>
          {/if}
          {#if item.isMissing}
            <span
              data-testid="prep-row-missing-file-badge"
              title="Source file is missing from the Vault"
              class="inline-flex shrink-0 items-center gap-1 rounded-full bg-rose-50 px-1.5 py-0.5 text-[11px] font-semibold text-rose-700 ring-1 ring-rose-200/80"
            >
              <AlertTriangle class="h-3 w-3" aria-hidden="true" />
              <span>Missing file</span>
            </span>
          {/if}
        </div>
        {#if contextHint}
          <p class="mt-0.5 truncate text-[11px] text-slate-500" title={contextHint}>
            {contextHint}
          </p>
        {/if}
      </div>

      <button
        type="button"
        data-testid="prep-row-already-made-btn"
        aria-pressed={item.alreadyMade}
        aria-busy={alreadyMadeBusy ? 'true' : undefined}
        disabled={alreadyMadeBusy}
        title={item.alreadyMade
          ? 'Vault-wide: Clear Already Made across all Timetable Weeks'
          : 'Vault-wide: Mark as Already Made across all Timetable Weeks'}
        onclick={() => void handleToggleAlreadyMade(item, rowKey)}
        class="inline-flex min-h-6 shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium transition disabled:opacity-60 {FOCUS_RING} {item.alreadyMade
          ? 'bg-emerald-50 text-emerald-800 ring-1 ring-emerald-200 hover:bg-emerald-100'
          : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
      >
        {#if alreadyMadeBusy}
          <Loader2
            data-testid="prep-already-made-busy-spinner"
            class="h-3 w-3 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />
        {:else}
          <PackageCheck class="h-3 w-3" aria-hidden="true" />
        {/if}
        <span>Already Made</span>
      </button>
    </div>

    <!-- Prep Step checkboxes & week-only customize/restore controls -->
    {#if item.steps.length > 0 || (!item.alreadyMade && removedDefaultSteps.length > 0)}
      <div class="mt-2.5 flex flex-wrap items-center gap-1.5">
        {#each displayedSteps as step (step.step)}
          {@const satisfiedByAlreadyMade = step.satisfiedByAlreadyMade || item.alreadyMade}
          {@const checked = step.isCompleted || satisfiedByAlreadyMade}
          {@const stepBusy =
            Boolean(busyAssetKeys[`step:${item.assetId}:${step.step}`]) ||
            alreadyMadeBusy ||
            (isMarkingAllDone && !checked)}
          {@const isHighlightedStationStep =
            highlightStepKey !== null && step.step.toLocaleLowerCase() === highlightStepKey}
          <div
            data-testid="prep-step-pill"
            data-step={step.step}
            data-busy={stepBusy ? 'true' : 'false'}
            aria-busy={stepBusy ? 'true' : undefined}
            class="inline-flex min-h-6 items-center rounded-lg border text-xs transition {stepBusy
              ? 'opacity-60'
              : ''} {satisfiedByAlreadyMade
              ? 'border-emerald-200/80 bg-emerald-50/50 text-emerald-800/85'
              : checked
                ? 'border-emerald-200 bg-emerald-50/70 text-emerald-800'
                : isHighlightedStationStep
                  ? 'border-slate-300 bg-slate-50/80 text-slate-900'
                  : 'border-slate-200 bg-white text-slate-700'}"
          >
            <label
              class="inline-flex min-h-6 items-center gap-1.5 px-2 py-1 {satisfiedByAlreadyMade ||
              stepBusy
                ? 'cursor-default'
                : 'cursor-pointer'}"
            >
              <input
                type="checkbox"
                data-testid="prep-step-checkbox"
                data-step={step.step}
                data-satisfied-by-already-made={satisfiedByAlreadyMade ? 'true' : 'false'}
                {checked}
                disabled={satisfiedByAlreadyMade || stepBusy}
                aria-label="{step.label} for {item.title}"
                onchange={() => void handleToggleStep(item, step.step)}
                class={stepBusy
                  ? 'sr-only'
                  : 'h-3.5 w-3.5 rounded border-slate-300 text-emerald-600 focus:ring-emerald-600/40 disabled:cursor-not-allowed'}
              />
              {#if stepBusy}
                <span
                  data-testid="prep-step-busy-spinner"
                  class="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center"
                  aria-hidden="true"
                >
                  <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" />
                </span>
              {/if}
              <span
                class="font-medium {checked && !satisfiedByAlreadyMade
                  ? 'line-through decoration-emerald-500/60'
                  : ''}"
              >
                {step.label}
              </span>
              {#if step.isWeekOnly}
                <span
                  data-testid="prep-step-week-only-badge"
                  title="Added for this Timetable Week only"
                  class="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-medium leading-tight text-slate-600"
                >
                  This week
                </span>
              {/if}
            </label>
            {#if isCustomizing && !satisfiedByAlreadyMade}
              <button
                type="button"
                data-testid="prep-skip-step-btn"
                data-step={step.step}
                aria-label={step.isWeekOnly
                  ? `Remove one-off ${step.label} Prep Step for ${item.title}`
                  : `Skip ${step.label} Prep Step for ${item.title} this week`}
                title={step.isWeekOnly ? 'Remove for this week' : 'Skip for this week'}
                disabled={stepBusy}
                onclick={() => void handleRemoveWeekStep(item, step.step)}
                class="flex h-6 w-6 shrink-0 items-center justify-center rounded-r-lg border-l border-slate-200/80 text-slate-500 transition hover:bg-rose-50 hover:text-rose-700 disabled:opacity-40 {FOCUS_RING}"
              >
                <X class="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            {/if}
          </div>
        {/each}

        {#if isCustomizing && !item.alreadyMade}
          {#each removedDefaultSteps as removedStep (removedStep)}
            {@const restoreLabel = formatStepLabel(removedStep)}
            {@const restoreBusy = Boolean(busyAssetKeys[`restore:${item.assetId}:${removedStep}`])}
            <button
              type="button"
              data-testid="prep-restore-default-step-btn"
              data-step={removedStep}
              aria-busy={restoreBusy ? 'true' : undefined}
              disabled={restoreBusy}
              aria-label="Restore {restoreLabel} Prep Step for {item.title} this week"
              title="Restore skipped default Prep Step for this week"
              onclick={() => void handleRestoreDefaultStep(item, removedStep)}
              class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 bg-slate-50/80 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-emerald-300 hover:bg-emerald-50/60 hover:text-emerald-800 disabled:opacity-60 {FOCUS_RING}"
            >
              {#if restoreBusy}
                <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
              {:else}
                <RotateCcw class="h-3 w-3" aria-hidden="true" />
              {/if}
              <span>Restore {restoreLabel}</span>
            </button>
          {/each}
        {/if}

        {#if canMarkAllDone}
          <button
            type="button"
            data-testid="prep-mark-all-done-btn"
            aria-busy={isMarkingAllDone ? 'true' : undefined}
            disabled={isMarkingAllDone || alreadyMadeBusy}
            aria-label="Mark all remaining Prep Steps done for {item.title}"
            title="Mark all {remainingSteps.length} remaining Prep Steps done for this week"
            onclick={() =>
              void handleMarkAllStepsDone(
                item,
                remainingSteps.map((step) => step.step)
              )}
            class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-emerald-200/90 bg-emerald-50/70 px-2 py-0.5 text-[11px] font-medium text-emerald-800 transition hover:border-emerald-300 hover:bg-emerald-100/80 hover:text-emerald-900 disabled:opacity-60 {FOCUS_RING}"
          >
            {#if isMarkingAllDone}
              <Loader2
                data-testid="prep-mark-all-busy-spinner"
                class="h-3 w-3 animate-spin motion-reduce:animate-none"
                aria-hidden="true"
              />
            {:else}
              <CheckCheck class="h-3 w-3" aria-hidden="true" />
            {/if}
            <span>Mark all done</span>
          </button>
        {/if}

        {#if !item.alreadyMade && !item.prepNoPrepNeeded && !isAddingStep}
          <button
            type="button"
            data-testid="prep-add-week-step-btn"
            title="Add a one-off Prep Step for this week only"
            aria-label="Add This week Prep Step for {item.title}"
            onclick={() => openAddWeekStepForm(rowKey)}
            class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
          >
            <Plus class="h-3 w-3" aria-hidden="true" />
            <span>This week</span>
          </button>
        {/if}

        {#if !item.alreadyMade && !item.prepNoPrepNeeded}
          <button
            type="button"
            data-testid="prep-customize-steps-btn"
            aria-pressed={isCustomizing}
            aria-label={isCustomizing
              ? `Done customizing Prep Steps for ${item.title}`
              : `Customize Prep Steps for ${item.title} this week`}
            onclick={() => {
              if (isCustomizing) {
                customizingRowKey = null;
              } else {
                customizingRowKey = rowKey;
                addingStepRowKey = null;
                weekStepDraft = '';
                weekStepError = null;
              }
            }}
            class="inline-flex min-h-6 items-center gap-1 rounded-lg px-2 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {isCustomizing
              ? 'bg-slate-900 text-white hover:bg-slate-800'
              : 'border border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900'}"
          >
            <SlidersHorizontal class="h-3 w-3" aria-hidden="true" />
            <span>
              {isCustomizing
                ? 'Done'
                : removedDefaultSteps.length > 0
                  ? `Customize (${removedDefaultSteps.length} skipped)`
                  : 'Customize'}
            </span>
          </button>
        {/if}
      </div>
      {#if isCustomizing}
        <p class="mt-1.5 text-[11px] text-slate-500">
          Skip or restore steps for this week only.
        </p>
      {/if}
    {:else if item.prepNoPrepNeeded}
      <p class="mt-2 text-[11px] text-slate-500">No prep needed</p>
    {:else if !item.alreadyMade && !isAddingStep}
      <div class="mt-2">
        <button
          type="button"
          data-testid="prep-add-week-step-btn"
          title="Add a one-off Prep Step for this week only"
          aria-label="Add This week Prep Step for {item.title}"
          onclick={() => openAddWeekStepForm(rowKey)}
          class="inline-flex min-h-6 items-center gap-1 rounded-lg border border-dashed border-slate-300 px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-400 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
        >
          <Plus class="h-3 w-3" aria-hidden="true" />
          <span>This week</span>
        </button>
      </div>
    {/if}

    {#if isAddingStep}
      <form
        data-testid="prep-week-step-form"
        onsubmit={(e) => void handleSubmitWeekStep(item.assetId, rowKey, e)}
        class="mt-2 space-y-1"
      >
        <div class="flex items-center gap-1.5">
          <input
            use:focusOnMount
            type="text"
            bind:value={weekStepDraft}
            maxlength={80}
            aria-label="Add one-off Prep Step for {item.title}"
            aria-describedby="prep-week-step-hint-{rowKey}"
            data-testid="prep-week-step-input"
            placeholder="One-off Prep Step for this week…"
            oninput={() => {
              if (weekStepError) {
                weekStepError = null;
              }
            }}
            class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs text-slate-900 placeholder:text-slate-500 focus-visible:border-slate-400 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/40"
          />
          <button
            type="submit"
            data-testid="prep-week-step-submit-btn"
            aria-busy={isAddingWeekStepBusy ? 'true' : undefined}
            disabled={weekStepDraft.trim().length === 0 || isAddingWeekStepBusy}
            class="inline-flex min-h-6 items-center gap-1 rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60 {FOCUS_RING}"
          >
            {#if isAddingWeekStepBusy}
              <Loader2 class="h-3 w-3 animate-spin motion-reduce:animate-none" aria-hidden="true" />
            {/if}
            <span>Add</span>
          </button>
          <button
            type="button"
            aria-label="Cancel adding Prep Step"
            onclick={() => closeAddWeekStepForm(rowKey, item.assetId)}
            class="flex h-6 w-6 items-center justify-center rounded-lg text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 {FOCUS_RING}"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>
        <p
          id="prep-week-step-hint-{rowKey}"
          data-testid="prep-week-step-hint"
          class="text-[11px] text-slate-500"
        >
          Applies to this week only — edit defaults in Asset Inspector.
        </p>
      </form>
      {#if weekStepError}
        <p
          role="alert"
          data-testid="prep-week-step-error"
          class="mt-1 text-[11px] font-medium text-rose-700"
        >
          {weekStepError}
        </p>
      {/if}
    {/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  bind:this={drawerEl}
  tabindex="-1"
  id="timetable-prep-drawer"
  aria-label="Weekly Prep Checklist"
  data-testid="timetable-prep-drawer"
  onkeydown={handleDrawerKeydown}
  class="lv-drawer-right-enter absolute inset-y-0 right-0 z-30 flex w-96 max-w-[min(24rem,calc(100%-1rem))] shrink-0 flex-col border-l border-slate-200 bg-white shadow-xl focus:outline-none @[1140px]/timetable:static @[1140px]/timetable:z-auto @[1140px]/timetable:max-w-none @[1140px]/timetable:border-l @[1140px]/timetable:shadow-none"
>
  <!-- Drawer header -->
  <div class="border-b border-slate-200 px-4 py-3">
    <div class="flex items-start justify-between gap-2">
      <div class="flex min-w-0 items-start gap-2">
        <ClipboardCheck class="mt-0.5 h-4 w-4 shrink-0 text-slate-500" aria-hidden="true" />
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="truncate text-xs font-semibold text-slate-900">Prep Checklist</h2>
            <span
              data-testid="prep-drawer-summary-badge"
              class="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-semibold tabular-nums {checklist.totalAssets ===
              0
                ? 'bg-slate-100 text-slate-600'
                : checklist.isWeekReady
                  ? 'bg-emerald-50 text-emerald-700 ring-1 ring-emerald-200/80'
                  : 'bg-amber-50 text-amber-800 ring-1 ring-amber-200/90'}"
            >
              {#if checklist.isWeekReady && checklist.totalAssets > 0}
                <Check class="h-3 w-3" aria-hidden="true" />
              {/if}
              <span>{weekSummaryLabel}</span>
            </span>
          </div>
          <p
            data-testid="prep-drawer-week-label"
            class="mt-0.5 truncate text-[11px] font-medium tabular-nums text-slate-500"
          >
            {activeWeekRangeLabel}
          </p>
        </div>
      </div>
      <button
        type="button"
        aria-label="Close Prep Checklist drawer"
        onclick={onClose}
        class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md text-slate-500 transition hover:bg-slate-100 hover:text-slate-700 {FOCUS_RING}"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    {#if checklist.totalAssets > 0}
      <div
        data-testid="prep-drawer-progress"
        class="mt-2 flex items-center gap-2.5"
      >
        <div
          role="progressbar"
          data-testid="prep-drawer-progressbar"
          aria-label="Weekly prep progress"
          aria-valuemin={0}
          aria-valuemax={checklist.totalAssets}
          aria-valuenow={clampedReadyAssets}
          aria-valuetext="{clampedReadyAssets} of {checklist.totalAssets} Assets ready"
          class="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-slate-100"
        >
          <div
            data-testid="prep-drawer-progress-fill"
            style="width: {readinessPercent}%"
            class="h-full rounded-full transition-[width] duration-200 ease-out motion-reduce:transition-none {isAllAssetsReady
              ? 'bg-emerald-600'
              : 'bg-emerald-500'}"
          ></div>
        </div>
        <span
          data-testid="prep-drawer-progress-label"
          class="inline-flex shrink-0 items-center gap-1 text-[11px] tabular-nums {isAllAssetsReady
            ? 'font-semibold text-emerald-700'
            : 'font-medium text-slate-600'}"
        >
          {#if isAllAssetsReady}
            <Check class="h-3 w-3 text-emerald-600" aria-hidden="true" />
          {/if}
          <span>{clampedReadyAssets}/{checklist.totalAssets} ready</span>
        </span>
      </div>
    {/if}

    <div class="mt-2 flex items-center justify-between gap-2">
      <!-- Status filter segmented control -->
      <div
        role="group"
        aria-label="Prep status filter"
        class="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          data-testid="prep-filter-remaining"
          aria-pressed={statusFilter === 'remaining'}
          onclick={() => onChangeStatusFilter('remaining')}
          class="inline-flex min-h-6 items-center rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {statusFilter ===
          'remaining'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          Still to do
        </button>
        <button
          type="button"
          data-testid="prep-filter-all"
          aria-pressed={statusFilter === 'all'}
          onclick={() => onChangeStatusFilter('all')}
          class="inline-flex min-h-6 items-center rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {statusFilter ===
          'all'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          All
        </button>
      </div>

      {#if effectiveScope === 'all' && checklist.remainingPrintCount > 0}
        <button
          type="button"
          data-testid="prep-drawer-print-week-btn"
          data-print-scope="week"
          title="Open Print Batch for this week"
          onclick={onPrintWeek}
          class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-semibold text-white shadow-2xs transition hover:bg-slate-800 {FOCUS_RING}"
        >
          <Printer class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Print week ({checklist.remainingPrintCount})</span>
        </button>
      {:else if typeof effectiveScope === 'number' && selectedDaySummary && selectedDaySummary.remainingPrintCount > 0}
        {@const dayShort = selectedDaySummary.dayName.slice(0, 3)}
        <button
          type="button"
          data-testid="prep-drawer-print-day-btn"
          data-print-scope="day"
          title="Open Print Batch for {selectedDaySummary.dayName}"
          onclick={() => onPrintDay(effectiveScope)}
          class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-semibold text-white shadow-2xs transition hover:bg-slate-800 {FOCUS_RING}"
        >
          <Printer class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Print {dayShort} ({selectedDaySummary.remainingPrintCount})</span>
        </button>
      {:else if effectiveScope === 'unscheduled' && checklist.remainingUnscheduledPrintCount > 0}
        <button
          type="button"
          data-testid="prep-drawer-print-unscheduled-btn"
          data-print-scope="unscheduled"
          title="Open Print Batch for Unscheduled Tray"
          onclick={onPrintUnscheduled}
          class="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] font-semibold text-white shadow-2xs transition hover:bg-slate-800 {FOCUS_RING}"
        >
          <Printer class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Print Unscheduled ({checklist.remainingUnscheduledPrintCount})</span>
        </button>
      {:else if effectiveScope === 'unscheduled' && checklist.remainingPrintCount > 0}
        <button
          type="button"
          data-testid="prep-drawer-print-week-btn"
          data-print-scope="all-week"
          title="Open Print Batch for the full week (all days and Unscheduled Tray)"
          onclick={onPrintWeek}
          class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-[11px] font-semibold text-slate-700 shadow-2xs transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
        >
          <Printer class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
          <span>Print all week ({checklist.remainingPrintCount})</span>
        </button>
      {/if}
    </div>

    <!-- Day / scope filter chips -->
    <div
      role="group"
      aria-label="Day filter"
      class="mt-2.5 flex flex-wrap items-center gap-1"
    >
      <button
        type="button"
        data-testid="prep-scope-all"
        aria-pressed={effectiveScope === 'all'}
        onclick={() => onChangeScope('all')}
        class="inline-flex min-h-6 items-center rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
        'all'
          ? 'bg-slate-900 text-white'
          : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
      >
        All days
      </button>

      {#each activeDays as day (day.weekday)}
        {@const dayScopeLabel = formatDayScopeLabel(day)}
        <button
          type="button"
          data-testid="prep-scope-day-{day.weekday}"
          aria-pressed={effectiveScope === day.weekday}
          aria-label={dayScopeLabel}
          title={dayScopeLabel}
          onclick={() => onChangeScope(day.weekday)}
          class="inline-flex min-h-6 items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
          day.weekday
            ? 'bg-slate-900 text-white'
            : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
        >
          <span>{day.dayName.slice(0, 3)}</span>
          {#if day.remainingTotalCount > 0}
            <span
              aria-hidden="true"
              class="rounded-full px-1.5 text-[11px] font-semibold leading-tight tabular-nums {effectiveScope ===
              day.weekday
                ? 'bg-amber-400/25 text-amber-200'
                : 'bg-amber-100 text-amber-800'}"
            >
              {day.remainingTotalCount}
            </span>
          {/if}
        </button>
      {/each}

      {#if checklist.unscheduledAssetIds.length > 0}
        <button
          type="button"
          data-testid="prep-scope-unscheduled"
          aria-pressed={effectiveScope === 'unscheduled'}
          aria-label={unscheduledScopeLabel}
          title={unscheduledScopeLabel}
          onclick={() => onChangeScope('unscheduled')}
          class="inline-flex min-h-6 items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium transition {FOCUS_RING} {effectiveScope ===
          'unscheduled'
            ? 'bg-slate-900 text-white'
            : 'bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900'}"
        >
          <span>Unscheduled</span>
          {#if checklist.remainingUnscheduledTotalCount > 0}
            <span
              aria-hidden="true"
              class="rounded-full px-1.5 text-[11px] font-semibold leading-tight tabular-nums {effectiveScope ===
              'unscheduled'
                ? 'bg-amber-400/25 text-amber-200'
                : 'bg-amber-100 text-amber-800'}"
            >
              {checklist.remainingUnscheduledTotalCount}
            </span>
          {/if}
        </button>
      {/if}
    </div>

    <!-- Station grouping toggle (By day vs. By step) -->
    <div class="mt-2.5 flex items-center justify-between gap-2 border-t border-slate-100 pt-2">
      <div
        role="group"
        aria-label="Group prep checklist by"
        data-testid="prep-group-by-toggle"
        class="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5"
      >
        <button
          type="button"
          data-testid="prep-group-by-day"
          aria-pressed={groupBy === 'day'}
          onclick={() => setGroupBy('day')}
          class="inline-flex min-h-6 items-center rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {groupBy ===
          'day'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          By day
        </button>
        <button
          type="button"
          data-testid="prep-group-by-step"
          aria-pressed={groupBy === 'step'}
          onclick={() => setGroupBy('step')}
          class="inline-flex min-h-6 items-center rounded-md px-2.5 py-1 text-[11px] font-semibold transition {FOCUS_RING} {groupBy ===
          'step'
            ? 'bg-white text-slate-900 shadow-2xs'
            : 'text-slate-600 hover:text-slate-900'}"
        >
          By step
        </button>
      </div>
      {#if groupBy === 'step'}
        <span class="text-[11px] text-slate-500">Batch by station</span>
      {/if}
    </div>
  </div>

  {#if errorMessage && errorMessage !== weekStepError}
    <div
      role="alert"
      data-testid="prep-drawer-error-alert"
      class="mx-4 mt-3 flex items-start justify-between gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
    >
      <div class="flex min-w-0 items-start gap-1.5">
        <AlertCircle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" aria-hidden="true" />
        <span class="break-words">{errorMessage}</span>
      </div>
      {#if onDismissError}
        <button
          type="button"
          onclick={onDismissError}
          class="inline-flex min-h-6 shrink-0 items-center rounded px-1.5 py-0.5 text-[11px] font-medium text-rose-700 transition hover:bg-rose-100 {FOCUS_RING}"
        >
          Dismiss
        </button>
      {/if}
    </div>
  {/if}

  <!-- Scrollable checklist body -->
  <div class="flex-1 space-y-5 overflow-y-auto px-4 py-4">
    {#if statusFilter === 'remaining' && visibleRecentlyDoneCount > 0}
      <div
        data-testid="prep-recently-done-bar"
        class="flex items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/90 px-3 py-1.5 text-[11px] text-slate-600"
      >
        <span>
          {visibleRecentlyDoneCount}
          {visibleRecentlyDoneCount === 1 ? 'item' : 'items'} updated just now
        </span>
        <button
          type="button"
          data-testid="prep-clear-done-btn"
          onclick={() => void handleClearDone()}
          class="inline-flex min-h-6 items-center rounded px-2 py-0.5 font-semibold text-slate-700 transition hover:bg-slate-200/70 hover:text-slate-900 {FOCUS_RING}"
        >
          Clear done
        </button>
      </div>
    {/if}

    {#if checklist.totalAssets === 0}
      <div
        data-testid="prep-drawer-empty"
        class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-8 text-center"
      >
        <ClipboardCheck class="mx-auto h-6 w-6 text-slate-500" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-slate-700">No printable Assets scheduled</p>
        <p class="mt-1 text-[11px] text-slate-500">
          Add PDF, Office, or image Assets (or Lessons with Assets) to your Timetable Week to track
          weekly Prep Steps.
        </p>
      </div>
    {:else if selectedDaySummary && selectedDaySummary.totalAssets === 0}
      <div
        data-testid="prep-drawer-empty-day"
        class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 px-4 py-7 text-center"
      >
        <ClipboardCheck class="mx-auto h-6 w-6 text-slate-500" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-slate-700">
          No printable Assets scheduled for {selectedDaySummary.dayName}
        </p>
        <p class="mt-1 text-[11px] text-slate-500">
          Schedule a PDF, Office, or image Asset on {selectedDaySummary.dayName} to track its Prep
          Steps here.
        </p>
      </div>
    {:else if !hasAnyVisibleRows && !isSingleDayReadyView}
      <div
        data-testid="prep-drawer-all-ready"
        class="rounded-xl border border-emerald-200/80 bg-emerald-50/60 px-4 py-7 text-center"
      >
        <CheckCircle2 class="mx-auto h-6 w-6 text-emerald-600" aria-hidden="true" />
        <p class="mt-2 text-xs font-semibold text-emerald-900">
          {selectedDaySummary
            ? `All prepped for ${selectedDaySummary.dayName}!`
            : effectiveScope === 'unscheduled'
              ? 'All Unscheduled Tray items are prepped!'
              : 'All prepped for this week!'}
        </p>
        <p class="mt-1 text-[11px] text-emerald-800">
          Everything here is prepped and ready for class.
        </p>
        {#if statusFilter === 'remaining'}
          <button
            type="button"
            onclick={() => onChangeStatusFilter('all')}
            class="mt-3 inline-flex min-h-6 items-center rounded-lg border border-emerald-300 bg-white px-3 py-1 text-[11px] font-semibold text-emerald-800 transition hover:bg-emerald-50 {FOCUS_RING}"
          >
            Show all Assets
          </button>
        {/if}
      </div>
    {:else if groupBy === 'step'}
      {#each visibleStepGroups as group (group.key)}
        <section
          aria-label="{group.label} Prep Step"
          data-testid="prep-step-section"
          data-step-key={group.key}
          class="space-y-2"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <h3 class="truncate text-xs font-semibold text-slate-900">
                {group.label}
              </h3>
              <span
                data-testid="prep-step-section-count"
                class="rounded-full px-1.5 py-0.5 text-[11px] font-semibold tabular-nums {group.remainingCount ===
                0
                  ? 'bg-emerald-50 text-emerald-700'
                  : 'bg-amber-50 text-amber-800'}"
              >
                {group.remainingCount === 0
                  ? 'Ready'
                  : `${group.remainingCount} remaining`}
              </span>
            </div>
          </div>

          <div class="space-y-2">
            {#each group.items as entry (entry.item.assetId)}
              {@render assetChecklistRow(entry.item, `step-${group.key}`, group.key)}
            {/each}
          </div>
        </section>
      {/each}

      {#if visibleStepLessItems.length > 0}
        <section
          aria-label="No active Prep Steps"
          data-testid="prep-stepless-section"
          class="space-y-2"
        >
          <div class="flex items-center gap-2">
            <h3 class="text-xs font-semibold text-slate-900">No active steps</h3>
            <span class="rounded-full bg-slate-100 px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600">
              {visibleStepLessItems.length}
            </span>
          </div>

          <div class="space-y-2">
            {#each visibleStepLessItems as item (item.assetId)}
              {@render assetChecklistRow(item, 'stepless')}
            {/each}
          </div>
        </section>
      {/if}
    {:else}
      {#each visibleDaySections as section (section.day.weekday)}
        {@const pill = formatDayPrepPill(section.day)}
        <section
          aria-label="{section.day.dayName} Prep Checklist"
          data-testid="prep-day-section"
          data-weekday={section.day.weekday}
          class="space-y-2"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex min-w-0 items-center gap-2">
              <h3 class="truncate text-xs font-semibold text-slate-900">
                {section.day.dayName}
              </h3>
              <span class="text-[11px] text-slate-500">
                {formatDayHeaderDate(section.day.date)}
              </span>
              {#if pill}
                <span
                  class="rounded-full px-1.5 py-0.5 text-[11px] font-semibold tabular-nums {pill.isReady
                    ? 'bg-emerald-50 text-emerald-700'
                    : 'bg-amber-50 text-amber-800'}"
                >
                  {pill.label}
                </span>
              {/if}
            </div>

            {#if effectiveScope === 'all' && section.day.remainingPrintCount > 0}
              <button
                type="button"
                data-testid="prep-drawer-print-day-btn"
                onclick={() => onPrintDay(section.day.weekday)}
                class="inline-flex min-h-6 shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
              >
                <Printer class="h-3 w-3" aria-hidden="true" />
                <span>Print ({section.day.remainingPrintCount})</span>
              </button>
            {:else if typeof effectiveScope === 'number' && section.day.totalAssets > 0 && section.day.remainingPrintCount === 0}
              <button
                type="button"
                data-testid="prep-drawer-reprint-day-btn"
                title="Open Print Batch to reprint {section.day.dayName} Assets"
                onclick={() => onPrintDay(section.day.weekday)}
                class="inline-flex min-h-6 shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:border-slate-300 hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
              >
                <Printer class="h-3 w-3" aria-hidden="true" />
                <span>Reprint</span>
              </button>
            {/if}
          </div>

          {#if section.items.length > 0}
            <div class="space-y-2">
              {#each section.items as item (item.assetId)}
                {@render assetChecklistRow(
                  item,
                  `day-${section.day.weekday}`,
                  null,
                  effectiveScope === 'all' ? getAlsoDayLabels(item.assetId, section.day.weekday) : []
                )}
              {/each}
            </div>
          {:else if section.onlyRepeatedFromEarlierDays}
            <p
              data-testid="prep-day-repeated-note"
              class="rounded-lg border border-slate-200/70 bg-slate-50/70 px-3 py-2 text-[11px] text-slate-600"
            >
              {section.allDayAssetsRepeated
                ? `All Assets for ${section.day.dayName} are listed on earlier days above.`
                : `Remaining Assets for ${section.day.dayName} are listed on earlier days above.`}
            </p>
          {:else}
            <div
              data-testid="prep-day-ready-card"
              class="rounded-xl border border-emerald-200/80 bg-emerald-50/60 px-4 py-5 text-center"
            >
              <CheckCircle2 class="mx-auto h-5 w-5 text-emerald-600" aria-hidden="true" />
              <p class="mt-2 text-xs font-semibold text-emerald-900">
                Everything for {section.day.dayName} is prepped and ready for class.
              </p>
              {#if statusFilter === 'remaining'}
                <button
                  type="button"
                  data-testid="prep-day-show-all-btn"
                  onclick={() => onChangeStatusFilter('all')}
                  class="mt-3 inline-flex min-h-6 items-center rounded-lg border border-emerald-300 bg-white px-3 py-1 text-[11px] font-semibold text-emerald-800 transition hover:bg-emerald-50 {FOCUS_RING}"
                >
                  Show all {section.day.dayName} Assets
                </button>
              {/if}
            </div>
          {/if}
        </section>
      {/each}

      {#if visibleUnscheduledItems.length > 0}
        <section
          aria-label="Unscheduled Tray Prep Checklist"
          data-testid="prep-unscheduled-section"
          class="space-y-2"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <h3 class="text-xs font-semibold text-slate-900">Unscheduled Tray</h3>
              {#if unscheduledPill}
                <span
                  data-testid="prep-unscheduled-status-pill"
                  class="rounded-full px-1.5 py-0.5 text-[11px] font-semibold tabular-nums {unscheduledPill.isReady
                    ? 'bg-emerald-50 text-emerald-700'
                    : 'bg-amber-50 text-amber-800'}"
                >
                  {unscheduledPill.label}
                </span>
              {/if}
            </div>

            {#if effectiveScope === 'all' && checklist.remainingUnscheduledPrintCount > 0}
              <button
                type="button"
                data-testid="prep-drawer-print-unscheduled-btn"
                onclick={onPrintUnscheduled}
                class="inline-flex min-h-6 shrink-0 items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-700 transition hover:bg-slate-50 hover:text-slate-900 {FOCUS_RING}"
              >
                <Printer class="h-3 w-3" aria-hidden="true" />
                <span>Print ({checklist.remainingUnscheduledPrintCount})</span>
              </button>
            {/if}
          </div>

          <div class="space-y-2">
            {#each visibleUnscheduledItems as item (item.assetId)}
              {@render assetChecklistRow(item, 'unscheduled')}
            {/each}
          </div>
        </section>
      {/if}
    {/if}
  </div>

  {#if weeklyPropsCount > 0}
    <div class="shrink-0 border-t border-slate-200 bg-slate-50/70 px-4 py-2">
      <button
        type="button"
        data-testid="prep-drawer-props-link"
        onclick={() => onOpenWeeklyProps?.()}
        class="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:bg-slate-200/60 hover:text-slate-900 {FOCUS_RING}"
      >
        <Package class="h-3.5 w-3.5 shrink-0 text-slate-500" aria-hidden="true" />
        <span class="min-w-0 truncate">
          {weeklyPropsCount} physical {weeklyPropsCount === 1 ? 'Prop' : 'Props'} also needed this week →
        </span>
      </button>
    </div>
  {/if}
</aside>
