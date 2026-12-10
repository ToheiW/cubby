<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ArrowUpRight,
    Calendar,
    Check,
    Link2,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarTodo } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import {
    formatEventDateSpan,
    formatShortIsoDate,
    isValidIsoDate,
  } from '$lib/utils/calendarDate';
  import { getTodayIsoDate } from '$lib/utils/timetableDate';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';

  interface Props {
    todo: CalendarTodo;
    onClose: () => void;
  }

  let { todo, onClose }: Props = $props();

  const calendar = useCalendarStore();

  let title = $state('');
  let dueDate = $state('');
  let eventId = $state('');
  let notes = $state('');

  let formError = $state<string | null>(null);
  let saveNotice = $state<string | null>(null);
  let isSaving = $state(false);
  let isTogglingCompleted = $state(false);

  let deleteConfirmOpen = $state(false);
  let isDeleting = $state(false);
  let deleteError = $state<string | null>(null);

  let syncedTodoId = $state<string | null>(null);
  let syncedUpdatedAt = $state<string | null>(null);
  let syncedTitle = $state('');
  let syncedDueDate = $state('');
  let syncedEventId = $state('');
  let syncedNotes = $state('');

  const todayIso = $derived(getTodayIsoDate());
  const isCompleted = $derived(todo.completedAt !== null);
  const isOverdue = $derived(
    !isCompleted && todo.dueDate !== null && todo.dueDate < todayIso
  );

  const availableEvents = $derived(
    [...calendar.events].sort(
      (a, b) => a.startDate.localeCompare(b.startDate) || a.title.localeCompare(b.title)
    )
  );

  const selectedLinkedEvent = $derived(
    eventId ? (calendar.eventsById.get(eventId) ?? null) : null
  );

  const isDirty = $derived(
    title.trim() !== todo.title ||
      dueDate.trim() !== (todo.dueDate ?? '') ||
      eventId.trim() !== (todo.eventId ?? '') ||
      notes.trim() !== (todo.notes ?? '')
  );

  // Sync local form fields when switching to another Todo, or on external live-sync when form has no unsaved local edits
  $effect(() => {
    const prevId = untrack(() => syncedTodoId);
    const prevUpdatedAt = untrack(() => syncedUpdatedAt);
    const switchingTodo = todo.id !== prevId;
    const updatedExternally = !switchingTodo && todo.updatedAt !== prevUpdatedAt;

    if (!switchingTodo && !updatedExternally) {
      return;
    }

    const hasLocalEdits = untrack(
      () =>
        title.trim() !== syncedTitle ||
        dueDate.trim() !== syncedDueDate ||
        eventId.trim() !== syncedEventId ||
        notes.trim() !== syncedNotes
    );

    if (switchingTodo || !hasLocalEdits) {
      title = todo.title;
      dueDate = todo.dueDate ?? '';
      eventId = todo.eventId ?? '';
      notes = todo.notes ?? '';
      syncedTitle = todo.title;
      syncedDueDate = todo.dueDate ?? '';
      syncedEventId = todo.eventId ?? '';
      syncedNotes = todo.notes ?? '';
      formError = null;
      if (switchingTodo) {
        saveNotice = null;
        deleteConfirmOpen = false;
        deleteError = null;
      }
    }

    syncedTodoId = todo.id;
    syncedUpdatedAt = todo.updatedAt;
  });

  function validateForm(): string | null {
    if (!title.trim()) {
      return 'Todo title is required.';
    }
    const trimmedDue = dueDate.trim();
    if (trimmedDue.length > 0 && !isValidIsoDate(trimmedDue)) {
      return 'Enter a valid due date.';
    }
    return null;
  }

  async function handleSave(submitEvent: SubmitEvent) {
    submitEvent.preventDefault();
    if (isSaving) {
      return;
    }

    formError = null;
    saveNotice = null;

    const validation = validateForm();
    if (validation) {
      formError = validation;
      return;
    }

    const trimmedTitle = title.trim();
    const trimmedDue = dueDate.trim();
    const trimmedEventId = eventId.trim();
    const trimmedNotes = notes.trim();

    isSaving = true;
    try {
      const updated = await calendar.updateTodo({
        id: todo.id,
        title: trimmedTitle,
        dueDate: trimmedDue.length > 0 ? trimmedDue : null,
        clearDueDate: trimmedDue.length === 0,
        eventId: trimmedEventId.length > 0 ? trimmedEventId : null,
        clearEventId: trimmedEventId.length === 0,
        notes: trimmedNotes.length > 0 ? trimmedNotes : null,
        clearNotes: trimmedNotes.length === 0,
      });

      if (updated) {
        syncedUpdatedAt = updated.updatedAt;
        title = updated.title;
        dueDate = updated.dueDate ?? '';
        eventId = updated.eventId ?? '';
        notes = updated.notes ?? '';
        syncedTitle = updated.title;
        syncedDueDate = updated.dueDate ?? '';
        syncedEventId = updated.eventId ?? '';
        syncedNotes = updated.notes ?? '';
        saveNotice = 'Saved';
        calendar.announce(`Saved changes to "${updated.title}".`);
      } else {
        formError = calendar.errorMessage ?? 'Could not save Todo changes.';
      }
    } finally {
      isSaving = false;
    }
  }

  async function handleToggleCompleted() {
    if (isTogglingCompleted) {
      return;
    }
    isTogglingCompleted = true;
    try {
      await calendar.toggleTodoCompleted(todo.id, !isCompleted);
    } finally {
      isTogglingCompleted = false;
    }
  }

  async function handleConfirmDelete() {
    if (isDeleting) {
      return;
    }
    deleteError = null;
    isDeleting = true;
    const deletedTitle = todo.title;
    try {
      const ok = await calendar.deleteTodo(todo.id);
      if (ok) {
        deleteConfirmOpen = false;
        calendar.announce(`Deleted todo "${deletedTitle}".`);
      } else {
        deleteError = calendar.errorMessage ?? 'Could not delete Todo.';
      }
    } finally {
      isDeleting = false;
    }
  }

  function handleWindowKeydown(kbEvent: KeyboardEvent) {
    if (kbEvent.key !== 'Escape') {
      return;
    }
    if (calendar.quickAddPopover || calendar.dayOverflowPopover) {
      return;
    }
    kbEvent.preventDefault();
    if (deleteConfirmOpen) {
      deleteConfirmOpen = false;
      return;
    }
    onClose();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  role="dialog"
  aria-label="Todo Inspector"
  data-testid="calendar-todo-inspector-drawer"
  class="lv-drawer-right-enter fixed inset-y-0 right-0 z-40 flex w-full max-w-md flex-col border-l border-slate-200 bg-white shadow-2xl"
>
  <!-- Inspector Header -->
  <header class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
    <div class="flex min-w-0 items-center gap-2.5">
      <button
        type="button"
        role="checkbox"
        aria-checked={isCompleted}
        aria-label={isCompleted ? 'Mark todo open' : 'Mark todo completed'}
        disabled={isTogglingCompleted}
        onclick={() => void handleToggleCompleted()}
        class="flex h-5 w-5 shrink-0 items-center justify-center rounded-md border transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50 {isCompleted
          ? 'border-emerald-600 bg-emerald-600 text-white'
          : 'border-slate-300 bg-white text-transparent hover:border-emerald-600 hover:text-emerald-600/50'}"
      >
        <Check class="h-3.5 w-3.5" strokeWidth={3} aria-hidden="true" />
      </button>

      <div class="min-w-0">
        <h2 class="truncate text-sm font-semibold text-slate-900">Todo</h2>
        <p
          class="truncate text-[11px] tabular-nums {isCompleted
            ? 'text-emerald-700'
            : isOverdue
              ? 'text-rose-700'
              : 'text-slate-500'}"
        >
          {#if isCompleted}
            Completed
          {:else if todo.dueDate}
            Due {formatShortIsoDate(todo.dueDate)}
          {:else}
            No date
          {/if}
        </p>
      </div>
    </div>

    <div class="flex shrink-0 items-center gap-1.5">
      {#if saveNotice}
        <span class="rounded-full bg-emerald-50 px-2 py-0.5 text-[11px] font-medium text-emerald-700">
          {saveNotice}
        </span>
      {/if}
      <button
        type="button"
        aria-label="Close todo inspector"
        onclick={onClose}
        class="flex h-7 w-7 items-center justify-center rounded-lg text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <X class="h-4 w-4" />
      </button>
    </div>
  </header>

  <!-- Scrollable body -->
  <div class="flex-1 space-y-5 overflow-y-auto px-5 py-4">
    <form id="calendar-todo-inspector-form" onsubmit={(e) => void handleSave(e)} class="space-y-4">
      <!-- Title -->
      <div>
        <label for="inspector-todo-title" class="block text-xs font-medium text-slate-600">
          Todo title
        </label>
        <input
          id="inspector-todo-title"
          type="text"
          bind:value={title}
          placeholder="e.g. Send costume note"
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm font-semibold text-slate-900 placeholder:font-normal placeholder:text-slate-400 transition focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>

      <!-- Explicit Due Date -->
      <div>
        <div class="flex items-center justify-between">
          <label
            for="inspector-todo-due-date"
            class="inline-flex items-center gap-1 text-xs font-medium text-slate-600"
          >
            <Calendar class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Due date</span>
          </label>
          {#if dueDate.trim().length > 0}
            <button
              type="button"
              onclick={() => {
                dueDate = '';
              }}
              class="text-[11px] font-medium text-slate-500 transition hover:text-slate-800 focus-visible:outline-none focus-visible:underline"
            >
              Clear due date
            </button>
          {/if}
        </div>
        <input
          id="inspector-todo-due-date"
          type="date"
          value={dueDate}
          oninput={(e) => {
            dueDate = (e.currentTarget as HTMLInputElement).value;
          }}
          onchange={(e) => {
            dueDate = (e.currentTarget as HTMLInputElement).value;
          }}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
        {#if !dueDate.trim() && selectedLinkedEvent}
          <p class="mt-1 text-[11px] leading-relaxed text-slate-500">
            Undated linked Todos stay in No Date and do not appear on the Month grid unless you set a due date.
          </p>
        {/if}
      </div>

      <!-- Linked Calendar Event -->
      <div>
        <div class="flex items-center justify-between">
          <label
            for="inspector-todo-event"
            class="inline-flex items-center gap-1 text-xs font-medium text-slate-600"
          >
            <Link2 class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Linked Calendar Event</span>
          </label>
          {#if eventId.trim().length > 0}
            <button
              type="button"
              onclick={() => {
                eventId = '';
              }}
              class="text-[11px] font-medium text-slate-500 transition hover:text-slate-800 focus-visible:outline-none focus-visible:underline"
            >
              Clear event
            </button>
          {/if}
        </div>

        <select
          id="inspector-todo-event"
          bind:value={eventId}
          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        >
          <option value="">None (standalone)</option>
          {#each availableEvents as ev (ev.id)}
            <option value={ev.id}>
              {ev.title} ({formatEventDateSpan(ev.startDate, ev.endDate)})
            </option>
          {/each}
        </select>

        {#if selectedLinkedEvent}
          {@const linkedColor = getThemeColorOption(selectedLinkedEvent.color)}
          <div
            class="mt-2 flex items-center justify-between gap-2 rounded-lg border border-slate-200/80 bg-slate-50/70 px-2.5 py-1.5"
          >
            <div class="flex min-w-0 items-center gap-1.5">
              <span
                class="h-2 w-2 shrink-0 rounded-full {linkedColor.swatchClass}"
                aria-hidden="true"
              ></span>
              <span class="truncate text-xs font-medium text-slate-800">
                {selectedLinkedEvent.title}
              </span>
              <span class="shrink-0 text-[11px] tabular-nums text-slate-500">
                {formatEventDateSpan(selectedLinkedEvent.startDate, selectedLinkedEvent.endDate)}
              </span>
            </div>
            <button
              type="button"
              onclick={() => void calendar.openEvent(selectedLinkedEvent.id)}
              class="inline-flex shrink-0 items-center gap-1 rounded-md px-2 py-1 text-[11px] font-semibold text-emerald-700 transition hover:bg-emerald-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
            >
              <span>Open event</span>
              <ArrowUpRight class="h-3 w-3" aria-hidden="true" />
            </button>
          </div>
        {/if}
      </div>

      <!-- Notes -->
      <div>
        <label for="inspector-todo-notes" class="block text-xs font-medium text-slate-600">
          Notes
        </label>
        <textarea
          id="inspector-todo-notes"
          rows={4}
          bind:value={notes}
          placeholder="Store links, order numbers, parent reminders…"
          class="mt-1 w-full resize-y rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-xs leading-relaxed text-slate-800 placeholder:text-slate-400 transition focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        ></textarea>
      </div>

      {#if formError}
        <p
          role="alert"
          class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700"
        >
          {formError}
        </p>
      {/if}

      <div class="flex items-center justify-end gap-2">
        <button
          type="submit"
          disabled={isSaving || !isDirty}
          class="lv-press rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:cursor-not-allowed disabled:opacity-45"
        >
          {isSaving ? 'Saving…' : 'Save changes'}
        </button>
      </div>
    </form>

    {#if deleteConfirmOpen}
      <InlineConfirmBanner
        tone="danger"
        ariaLabel="Confirm delete Todo"
        testId="calendar-todo-delete-confirm"
        title="Delete {todo.title}?"
        confirmLabel="Delete Todo"
        busyLabel="Deleting…"
        isBusy={isDeleting}
        error={deleteError}
        onDismissError={() => {
          deleteError = null;
        }}
        onCancel={() => {
          deleteConfirmOpen = false;
          deleteError = null;
        }}
        onConfirm={() => void handleConfirmDelete()}
      >
        <span>This Todo will be permanently removed from this Vault.</span>
      </InlineConfirmBanner>
    {/if}
  </div>

  <!-- Inspector Footer -->
  <footer class="flex shrink-0 items-center justify-between gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
    <button
      type="button"
      disabled={isTogglingCompleted}
      onclick={() => void handleToggleCompleted()}
      class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50"
    >
      <Check class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
      <span>{isCompleted ? 'Reopen Todo' : 'Mark completed'}</span>
    </button>

    <button
      type="button"
      onclick={() => {
        deleteConfirmOpen = true;
        deleteError = null;
      }}
      class="inline-flex items-center gap-1 rounded-lg border border-rose-200 bg-white px-2.5 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500"
    >
      <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
      <span>Delete Todo</span>
    </button>
  </footer>
</div>
