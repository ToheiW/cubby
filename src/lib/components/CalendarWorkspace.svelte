<script lang="ts">
  import { CheckCircle2, RotateCcw, X } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import CalendarDayOverflowPopover from './CalendarDayOverflowPopover.svelte';
  import CalendarEventInspectorDrawer from './CalendarEventInspectorDrawer.svelte';
  import CalendarEventQuickAddPopover from './CalendarEventQuickAddPopover.svelte';
  import CalendarHeader from './CalendarHeader.svelte';
  import CalendarMonthGrid from './CalendarMonthGrid.svelte';
  import CalendarTodoInspectorDrawer from './CalendarTodoInspectorDrawer.svelte';
  import CalendarTodosRail from './CalendarTodosRail.svelte';
  import CalendarUpcomingView from './CalendarUpcomingView.svelte';

  const COMPACT_RAIL_BREAKPOINT_PX = 1024;
  const calendar = useCalendarStore();
  let workspaceEl = $state<HTMLDivElement | null>(null);

  function updateResponsiveLayout(width: number) {
    if (width <= 0) {
      return;
    }
    calendar.setCompactLayout(width < COMPACT_RAIL_BREAKPOINT_PX);
  }

  $effect(() => {
    const node = workspaceEl;
    if (!node) {
      return;
    }

    const initialWidth = node.getBoundingClientRect().width || node.clientWidth;
    updateResponsiveLayout(initialWidth);

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver((entries) => {
        const entry = entries[entries.length - 1];
        const measuredWidth =
          entry?.contentRect?.width ?? node.getBoundingClientRect().width ?? node.clientWidth;
        updateResponsiveLayout(measuredWidth);
      });
      observer.observe(node);
    }

    const handleResize = () => {
      updateResponsiveLayout(node.getBoundingClientRect().width || node.clientWidth);
    };
    window.addEventListener('resize', handleResize);

    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', handleResize);
    };
  });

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
    if (event.defaultPrevented || event.isComposing) {
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }
    if (
      typeof document !== 'undefined' &&
      document.querySelector('[role="dialog"], [role="alertdialog"], [role="menu"]') !== null
    ) {
      return;
    }
    if (isTextInputElement(event.target)) {
      return;
    }
    if ((event.key === '[' || event.key === 'h') && !event.shiftKey) {
      event.preventDefault();
      calendar.goToPreviousMonth();
    } else if ((event.key === ']' || event.key === 'l') && !event.shiftKey) {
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
  bind:this={workspaceEl}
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

    <!-- Persistent right-hand Todos rail on desktop (>= 1024px) -->
    {#if calendar.todosRailOpen && !calendar.todosRailCompact}
      <CalendarTodosRail presentation="rail" />
    {/if}
  </div>

  <!-- Compact (< 1024px) toggleable slide-over Todos drawer -->
  {#if calendar.todosRailOpen && calendar.todosRailCompact}
    <button
      type="button"
      aria-label="Close Todos drawer backdrop"
      onclick={() => calendar.setTodosRailOpen(false)}
      class="lv-backdrop-enter fixed inset-0 z-20 bg-slate-900/20 backdrop-blur-[1px]"
    ></button>
    <CalendarTodosRail
      presentation="drawer"
      onClose={() => calendar.setTodosRailOpen(false)}
    />
  {/if}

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

  <!-- Right-edge Todo inspector drawer -->
  {#if calendar.selectedTodo}
    <CalendarTodoInspectorDrawer
      todo={calendar.selectedTodo}
      onClose={() => calendar.clearSelection()}
    />
  {/if}

  {#if calendar.todoUndoToast}
    {@const toast = calendar.todoUndoToast}
    <div
      data-testid="calendar-todo-undo-toast"
      class="lv-toast-enter absolute bottom-4 left-5 z-50 flex max-w-md items-center gap-3 rounded-2xl border border-emerald-500/30 bg-slate-900 px-4 py-2.5 text-white shadow-xl"
    >
      <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-400" aria-hidden="true" />
      <p class="min-w-0 flex-1 truncate text-xs font-medium text-white">
        {toast.completed ? `Completed "${toast.title}"` : `Reopened "${toast.title}"`}
      </p>
      <button
        type="button"
        onclick={() => void calendar.undoLastTodoToggle()}
        class="lv-press inline-flex shrink-0 items-center gap-1 rounded-lg bg-emerald-600 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-emerald-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
      >
        <RotateCcw class="h-3 w-3" aria-hidden="true" />
        <span>Undo</span>
      </button>
      <button
        type="button"
        aria-label="Dismiss notification"
        onclick={() => calendar.dismissTodoUndoToast()}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-400"
      >
        <X class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    </div>
  {/if}

  <div class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {calendar.statusAnnouncement}
  </div>
</div>
