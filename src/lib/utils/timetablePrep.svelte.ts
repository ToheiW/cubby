import { SvelteMap, SvelteSet } from 'svelte/reactivity';
import type { TimetableStore } from '$lib/store/timetable.svelte';
import type { PrepChecklistAssetItem, PrepStepState } from '$lib/types';

const BUILTIN_LABELS: Record<string, string> = {
  print: 'Print',
  laminate: 'Laminate',
  cut: 'Cut',
};

export function formatStepLabel(step: string): string {
  return BUILTIN_LABELS[step.toLocaleLowerCase()] ?? step;
}

export function isStepDone(item: PrepChecklistAssetItem, step: PrepStepState): boolean {
  return step.isCompleted || step.satisfiedByAlreadyMade || item.alreadyMade;
}

interface PrepOptions {
  timetable: TimetableStore;
  getVaultGeneration: () => number;
  announce: (message: string) => void;
  showUndoToast: (message: string, undo: () => Promise<void>) => void;
}

export function createTimetablePrep({
  timetable,
  getVaultGeneration,
  announce,
  showUndoToast,
}: PrepOptions) {
  // Snapshot refreshes within a week must preserve pending actions and undo.
  const weekStart = $derived(timetable.week?.weekStartDate);
  const week = $derived({
    start: weekStart,
    selected: timetable.activeWeekStart,
    generation: getVaultGeneration(),
    busy: new SvelteSet<string>(),
  });

  // A different drawer view starts with no "Done just now" rows.
  const view = $derived({
    week,
    open: timetable.prepDrawerOpen,
    scope: timetable.prepDrawerScope,
    filter: timetable.prepDrawerStatusFilter,
    recent: new SvelteSet<string>(),
    pending: new SvelteMap<string, string[]>(),
  });

  function stepKey(assetId: string, step: string) {
    return `${assetId}:${step.toLocaleLowerCase()}`;
  }

  function isTracked(key: string) {
    if (view.filter !== 'remaining') return false;
    if (view.recent.has(key)) return true;
    for (const keys of view.pending.values()) {
      if (keys.includes(key)) return true;
    }
    return false;
  }

  function isItemInGraceState(item: PrepChecklistAssetItem) {
    return item.isReady && isTracked(item.assetId);
  }

  function isStepInGraceState(item: PrepChecklistAssetItem, step: PrepStepState) {
    return isStepDone(item, step) &&
      (isTracked(item.assetId) || isTracked(stepKey(item.assetId, step.step)));
  }

  // Undo and external writes can make a completed item incomplete again.
  $effect(() => {
    for (const key of view.recent) {
      const [assetId, ...parts] = key.split(':');
      const item = timetable.prepAssetById.get(assetId);
      const done = item && (parts.length === 0
        ? item.isReady
        : item.steps.some((step) =>
            stepKey(assetId, step.step) === key && isStepDone(item, step)
          ));
      if (!done) view.recent.delete(key);
    }
  });

  async function run<T>(
    key: string,
    action: () => Promise<T>,
    item?: PrepChecklistAssetItem,
    steps: string[] = []
  ): Promise<T | undefined> {
    const origin = view;
    const { busy, start, selected } = origin.week;
    if (!start || start !== selected || busy.has(key)) return;
    busy.add(key);
    // Keep completed rows mounted while the store refreshes the full snapshot.
    if (item && origin.filter === 'remaining') {
      const keys = steps.map((step) => stepKey(item.assetId, step));
      if (!item.isReady) keys.push(item.assetId);
      origin.pending.set(key, keys);
    }
    try {
      const result = await action();
      if (origin !== view) return;
      if (result) {
        for (const id of origin.pending.get(key) ?? []) origin.recent.add(id);
      }
      return result;
    } finally {
      origin.pending.delete(key);
      busy.delete(key);
    }
  }

  async function handleTogglePrepStep(assetId: string, step: string): Promise<boolean> {
    const origin = week;
    const originWeekStart = origin.start;
    if (!originWeekStart) {
      return false;
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const prevReady = prevItem?.isReady ?? false;
    const title = prevItem?.title ?? 'Asset';
    const prevStep = prevItem?.steps.find(
      (s) => s.step.toLocaleLowerCase() === step.toLocaleLowerCase()
    );
    const stepLabel = prevStep?.label ?? formatStepLabel(step);
    const wasCompleted = prevStep?.isCompleted ?? false;
    const wasRemainingFilter = timetable.prepDrawerStatusFilter === 'remaining';

    const updated = await timetable.toggleWeekAssetPrepStep(assetId, step, originWeekStart);
    if (!updated || week !== origin) {
      return false;
    }

    const nextItem = updated.items.find((item) => item.assetId === assetId);
    const nextStep = nextItem?.steps.find(
      (s) => s.step.toLocaleLowerCase() === step.toLocaleLowerCase()
    );
    const isNowCompleted = nextStep ? nextStep.isCompleted : !wasCompleted;
    if (isNowCompleted) {
      const remainingCount = nextItem
        ? nextItem.steps.filter((s) => !s.isCompleted && !s.satisfiedByAlreadyMade).length
        : 0;
      if (nextItem?.isReady || remainingCount === 0) {
        announce(`Marked ${stepLabel} done for ${title} — Ready`);
      } else {
        const unit = remainingCount === 1 ? 'Prep Step' : 'Prep Steps';
        announce(`Marked ${stepLabel} done for ${title} — ${remainingCount} ${unit} remaining`);
      }
    } else {
      announce(`Unchecked ${stepLabel} for ${title}`);
    }

    if (!prevReady && nextItem?.isReady && wasRemainingFilter) {
      showUndoToast(`Prepped '${title}'`, async () => {
        if (week !== origin) return;
        const undone = await timetable.setWeekAssetPrepStep(assetId, step, false, originWeekStart);
        if (undone && week === origin) {
          announce(`Undid marking ${stepLabel} done for ${title}`);
        }
      });
    }
    return true;
  }

  async function handleMarkAllPrepStepsDone(assetId: string, steps: string[]): Promise<boolean> {
    const origin = week;
    const originWeekStart = origin.start;
    if (!originWeekStart || steps.length === 0) {
      return false;
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const stepsToMark = Array.from(new Set(steps));

    const updated = await timetable.setWeekAssetPrepStepsBatch(
      stepsToMark.map((step) => ({ assetId, step, completed: true })),
      originWeekStart
    );
    if (!updated || week !== origin) {
      return false;
    }

    announce(`Marked all Prep Steps done for ${title}`);

    showUndoToast(`Prepped '${title}'`, async () => {
      if (week !== origin) return;
      const undone = await timetable.setWeekAssetPrepStepsBatch(
        stepsToMark.map((step) => ({ assetId, step, completed: false })),
        originWeekStart
      );
      if (undone && week === origin) {
        announce(`Undid marking all Prep Steps done for ${title}`);
      }
    });
    return true;
  }

  async function handleUpdateWeekPrepSteps(
    assetId: string,
    options: { addSteps?: string[]; removeSteps?: string[] }
  ): Promise<{ ok: boolean; error?: string | null }> {
    const origin = week;
    const originWeekStart = origin.start;
    if (!originWeekStart) {
      return { ok: false, error: 'No Timetable Week is loaded.' };
    }
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const addedStepKey =
      options.addSteps && options.addSteps.length === 1 ? options.addSteps[0] : null;
    const wasRemovedDefault =
      addedStepKey !== null &&
      (prevItem?.removedDefaultSteps ?? []).some(
        (s) => s.toLocaleLowerCase() === addedStepKey.toLocaleLowerCase()
      );
    const removedStepKey =
      options.removeSteps && options.removeSteps.length === 1 ? options.removeSteps[0] : null;
    const removedStepState = removedStepKey
      ? prevItem?.steps.find(
          (s) => s.step.toLocaleLowerCase() === removedStepKey.toLocaleLowerCase()
        )
      : undefined;

    const updated = await timetable.updateWeekAssetPrepSteps(
      assetId,
      options,
      originWeekStart
    );
    if (!updated) {
      return { ok: false, error: timetable.error };
    }

    if (week === origin) {
      if (addedStepKey) {
        const nextItem = updated.items.find((item) => item.assetId === assetId);
        const addedLabel =
          nextItem?.steps.find(
            (s) => s.step.toLocaleLowerCase() === addedStepKey.toLocaleLowerCase()
          )?.label ?? formatStepLabel(addedStepKey);
        announce(
          wasRemovedDefault
            ? `Restored ${addedLabel} for ${title} this week`
            : `Added ${addedLabel} to ${title} for this week`
        );
      } else if (removedStepKey) {
        const stepLabel = removedStepState?.label ?? formatStepLabel(removedStepKey);
        const wasCompleted = removedStepState?.isCompleted ?? false;
        const message = removedStepState?.isWeekOnly
          ? `Removed ${stepLabel} for ${title} this week`
          : `Skipped ${stepLabel} for ${title} this week`;
        announce(message);
        showUndoToast(message, async () => {
          if (week !== origin) return;
          const restored = await timetable.updateWeekAssetPrepSteps(
            assetId,
            { addSteps: [removedStepKey] },
            originWeekStart
          );
          if (restored && week === origin) {
            if (wasCompleted) {
              const completed = await timetable.setWeekAssetPrepStep(
                assetId,
                removedStepKey,
                true,
                originWeekStart
              );
              if (!completed || week !== origin) return;
            }
            announce(
              removedStepState?.isWeekOnly
                ? `Undid removing ${stepLabel} for ${title} this week`
                : `Undid skipping ${stepLabel} for ${title} this week`
            );
          }
        });
      }
    }

    return { ok: true };
  }

  async function handleTogglePrepAlreadyMade(
    assetId: string,
    alreadyMade: boolean
  ): Promise<boolean> {
    const origin = week;
    const prevItem = timetable.prepAssetById.get(assetId);
    const title = prevItem?.title ?? 'Asset';
    const prevNoPrepNeeded = prevItem?.prepNoPrepNeeded ?? false;

    const updated = await timetable.setAssetAlreadyMade(assetId, alreadyMade);
    if (!updated || week !== origin) {
      return false;
    }

    announce(
      alreadyMade
        ? `Marked ${title} as Already Made across all weeks`
        : `Cleared Already Made for ${title}`
    );

    const message = alreadyMade
      ? `Marked '${title}' as Already Made across all weeks`
      : `Cleared Already Made for '${title}'`;
    showUndoToast(message, async () => {
      if (week !== origin) return;
      const undone = await timetable.setAssetAlreadyMade(
        assetId,
        !alreadyMade,
        alreadyMade && prevNoPrepNeeded ? { prepNoPrepNeeded: true } : undefined
      );
      if (undone && week === origin) {
        announce(
          alreadyMade
            ? `Undid marking ${title} as Already Made`
            : `Undid clearing Already Made for ${title}`
        );
      }
    });
    return true;
  }

  return {
    isItemInGraceState,
    isStepInGraceState,
    clearDone: () => view.recent.clear(),
    isSavingAlreadyMade: (id: string) => week.busy.has(`already:${id}`),
    isMarkingAll: (id: string) => week.busy.has(`mark-all:${id}`),
    isAddingStep: (id: string) => week.busy.has(`week-step:${id}`),
    isSavingStep: (id: string, step: string) => week.busy.has(`step:${id}:${step}`),
    isRestoringStep: (id: string, step: string) => week.busy.has(`restore:${id}:${step}`),

    toggleStep(item: PrepChecklistAssetItem, step: string) {
      const current = item.steps.find((s) => s.step === step);
      return run(`step:${item.assetId}:${step}`,
        () => handleTogglePrepStep(item.assetId, step),
        item, current && !isStepDone(item, current) ? [step] : []);
    },

    markAllDone(item: PrepChecklistAssetItem, steps: string[]) {
      return run(`mark-all:${item.assetId}`,
        () => handleMarkAllPrepStepsDone(item.assetId, steps), item, steps);
    },

    toggleAlreadyMade(item: PrepChecklistAssetItem) {
      const remaining = item.steps.filter((s) => !isStepDone(item, s)).map((s) => s.step);
      return run(`already:${item.assetId}`,
        () => handleTogglePrepAlreadyMade(item.assetId, !item.alreadyMade), item, remaining);
    },

    removeStep(item: PrepChecklistAssetItem, step: string) {
      return run(`step:${item.assetId}:${step}`, async () => {
        const result = await handleUpdateWeekPrepSteps(item.assetId, { removeSteps: [step] });
        return result.ok;
      }, item);
    },

    restoreStep(item: PrepChecklistAssetItem, step: string) {
      return run(`restore:${item.assetId}:${step}`,
        () => handleUpdateWeekPrepSteps(item.assetId, { addSteps: [step] }));
    },

    addStep(assetId: string, step: string) {
      return run(`week-step:${assetId}`,
        () => handleUpdateWeekPrepSteps(assetId, { addSteps: [step] }));
    },
  };
}

export type TimetablePrep = ReturnType<typeof createTimetablePrep>;

export type OpenPrepDrawer = (
  options?: Parameters<TimetableStore['openPrepDrawer']>[0],
  trigger?: HTMLElement | null
) => void;
