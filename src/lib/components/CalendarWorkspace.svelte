<script lang="ts">
  import { useCalendarStore } from '$lib/context/appContext';
  import CalendarDayOverflowPopover from './CalendarDayOverflowPopover.svelte';
  import CalendarEventInspectorDrawer from './CalendarEventInspectorDrawer.svelte';
  import CalendarEventQuickAddPopover from './CalendarEventQuickAddPopover.svelte';
  import CalendarHeader from './CalendarHeader.svelte';
  import CalendarMonthGrid from './CalendarMonthGrid.svelte';
  import CalendarTodosRail from './CalendarTodosRail.svelte';
  import CalendarUpcomingView from './CalendarUpcomingView.svelte';

  const calendar = useCalendarStore();

  function isTextInputElement(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) {
      return false;
    }
    const tag = target.tagName;
    return (
      tag === 'INPUT' ||
      tag === 'TEXTAREA' ||
      tag === 'SELECT' ||
      target.isContentEditable
    );
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }
    if (isTextInputElement(event.target)) {
      return;
    }
    if (event.key === '[') {
      event.preventDefault();
      calendar.goToPreviousMonth();
    } else if (event.key === ']') {
      event.preventDefault();
      calendar.goToNextMonth();
    } else if (event.key === 't' || event.key === 'T') {
      event.preventDefault();
      calendar.goToToday();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  data-testid="calendar-workspace"
  class="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-[#f5f6f8]"
>
  <CalendarHeader />

  {#if calendar.errorMessage}
    <div
      role="alert"
      class="mx-5 mt-3 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-2.5 text-xs text-rose-800"
    >
      <span>{calendar.errorMessage}</span>
      <button
        type="button"
        onclick={() => calendar.clearError()}
        class="font-semibold text-rose-700 hover:text-rose-900"
      >
        Dismiss
      </button>
    </div>
  {/if}

  <!-- Split workspace: Calendar canvas (Month / Upcoming) + collapsible right Todos rail -->
  <div class="flex min-h-0 flex-1 overflow-hidden">
    <section
      aria-label="Calendar Events"
      data-testid="calendar-events-list"
      class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden"
    >
      {#if calendar.viewMode === 'upcoming'}
        <CalendarUpcomingView />
      {:else}
        <CalendarMonthGrid />
      {/if}
    </section>

    <!-- Right-hand Todos rail slot (Ticket 03 upgrades CalendarTodosRail in-place) -->
    {#if calendar.todosRailOpen}
      <CalendarTodosRail />
    {/if}
  </div>

  <!-- Anchored popovers -->
  {#if calendar.quickAddPopover}
    <CalendarEventQuickAddPopover
      state={calendar.quickAddPopover}
      onClose={() => calendar.closeQuickAdd()}
    />
  {/if}

  {#if calendar.dayOverflowPopover}
    <CalendarDayOverflowPopover
      state={calendar.dayOverflowPopover}
      onClose={() => calendar.closeDayOverflow()}
    />
  {/if}

  <!-- Right-edge Calendar Event inspector drawer (keeps Month grid visible) -->
  {#if calendar.selectedEvent || calendar.draftEvent}
    <CalendarEventInspectorDrawer
      event={calendar.selectedEvent}
      draft={calendar.draftEvent}
      onClose={() => calendar.clearSelection()}
    />
  {/if}

  <!-- Ticket 03 mounts CalendarTodoInspectorDrawer here when calendar.selectedTodo is set -->

  <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {calendar.statusAnnouncement}
  </div>
</div>
