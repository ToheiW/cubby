<script lang="ts">
  import { RefreshCw } from 'lucide-svelte';
  import { useTimetableStore } from '$lib/context/appContext';
  import type { TimetablePopovers } from '$lib/utils/timetablePopovers.svelte';

  let { popovers }: { popovers: TimetablePopovers } = $props();

  const timetable = useTimetableStore();
  const week = $derived(timetable.week);
  let dismissedTemplateBannerKeys = $state<Record<string, true>>({});
  const templateDiffSummary = $derived.by(() => {
    const template = timetable.template;
    if (!week || !template || !timetable.templateDiffers) {
      return null;
    }
    const templateRowsById = new Map(template.rows.map((r) => [r.id, r]));
    const weekTemplateRowIds = new Set(
      week.rows
        .map((r) => r.sourceTemplateRowId)
        .filter((id): id is string => id !== null)
    );
    const addedRows = template.rows.filter((r) => !weekTemplateRowIds.has(r.id)).length;
    const removedRowIds = new Set<string>();
    let updatedRows = 0;

    for (const row of week.rows) {
      if (row.sourceTemplateRowId === null) {
        continue;
      }
      const tplRow = templateRowsById.get(row.sourceTemplateRowId);
      if (!tplRow) {
        removedRowIds.add(row.id);
      } else {
        const rowMetaChanged =
          row.startTime !== tplRow.startTime ||
          (row.endTime ?? null) !== (tplRow.endTime ?? null) ||
          (row.defaultLabel ?? null) !== (tplRow.defaultLabel ?? null);
        if (rowMetaChanged) {
          updatedRows += 1;
        }
      }
    }

    const templateWeekdaySet = new Set(template.activeWeekdays);
    const weekWeekdaySet = new Set(week.days.map((d) => d.weekday));
    const removedWeekdays = new Set(
      week.days
        .filter((d) => !d.isExtraDay && !templateWeekdaySet.has(d.weekday))
        .map((d) => d.weekday)
    );
    const addedWeekdays = template.activeWeekdays.filter((wd) => !weekWeekdaySet.has(wd)).length;

    let movedItemsCount = 0;
    for (const row of week.rows) {
      const rowRemoved = removedRowIds.has(row.id);
      for (const slot of row.slots) {
        if (rowRemoved || removedWeekdays.has(slot.weekday)) {
          movedItemsCount += slot.items.length;
        }
      }
    }

    const parts: string[] = [];
    if (addedRows > 0) {
      parts.push(`${addedRows} ${addedRows === 1 ? 'row' : 'rows'} added`);
    }
    if (removedRowIds.size > 0) {
      parts.push(`${removedRowIds.size} ${removedRowIds.size === 1 ? 'row' : 'rows'} removed`);
    }
    if (updatedRows > 0) {
      parts.push(`${updatedRows} ${updatedRows === 1 ? 'row' : 'rows'} updated`);
    }
    if (addedWeekdays > 0) {
      parts.push(`${addedWeekdays} ${addedWeekdays === 1 ? 'day' : 'days'} added`);
    }
    if (removedWeekdays.size > 0) {
      parts.push(`${removedWeekdays.size} ${removedWeekdays.size === 1 ? 'day' : 'days'} removed`);
    }
    if (parts.length === 0) {
      parts.push('Slot defaults or row order updated');
    }
    if (movedItemsCount > 0) {
      parts.push(
        `${movedItemsCount} placed ${movedItemsCount === 1 ? 'item' : 'items'} will move safely to the Unscheduled Tray`
      );
    } else {
      parts.push('no placed items displaced');
    }

    return parts.join(' · ');
  });

  const templateBannerKey = $derived(
    week && timetable.templateDiffers
      ? `${week.weekStartDate}:${timetable.template?.updatedAt ?? ''}:${templateDiffSummary ?? ''}`
      : null
  );

  const showTemplateDiffersBanner = $derived(
    week !== null &&
      timetable.templateDiffers &&
      templateBannerKey !== null &&
      !dismissedTemplateBannerKeys[templateBannerKey]
  );
</script>

{#if showTemplateDiffersBanner}
  <div
    role="status"
    data-testid="template-differs-banner"
    class="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-amber-200 bg-amber-50/90 px-4 py-2 text-xs text-amber-950 lg:px-6"
  >
    <div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
      <span class="font-semibold text-amber-900">Schedule Template changed</span>
      {#if templateDiffSummary}
        <span data-testid="template-diff-preview" class="text-amber-800">
          {templateDiffSummary}.
        </span>
      {:else}
        <span class="text-amber-800">
          This week uses an earlier Schedule Template snapshot. Applying updates matching rows and
          moves any removed-row items safely to the Unscheduled Tray.
        </span>
      {/if}
    </div>
    <div class="flex shrink-0 items-center gap-2">
      <button
        type="button"
        aria-label="Dismiss Schedule Template notice for this week"
        onclick={() => {
          if (templateBannerKey) {
            dismissedTemplateBannerKeys = {
              ...dismissedTemplateBannerKeys,
              [templateBannerKey]: true,
            };
          }
        }}
        class="inline-flex shrink-0 items-center rounded-lg px-2.5 py-1 text-xs font-medium text-amber-900 transition hover:bg-amber-100/80 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50"
      >
        Keep as is
      </button>
      <button
        type="button"
        disabled={timetable.isApplyingTemplate}
        onclick={() => {
          popovers.close();
          void timetable.applyCurrentSchedule();
        }}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-amber-300 bg-white px-3 py-1 text-xs font-semibold text-amber-900 shadow-2xs transition hover:border-amber-400 hover:bg-amber-100/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/50 disabled:opacity-60"
      >
        <RefreshCw class="h-3.5 w-3.5 text-amber-700" aria-hidden="true" />
        <span>{timetable.isApplyingTemplate ? 'Applying…' : 'Apply Schedule Template'}</span>
      </button>
    </div>
  </div>
{/if}
