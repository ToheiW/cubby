<script lang="ts">
  import { untrack } from 'svelte';
  import {
    CalendarDays,
    Check,
    Clock,
    Copy,
    Plus,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { useCalendarStore } from '$lib/context/appContext';
  import type { CalendarDraftEvent } from '$lib/store/calendar.svelte';
  import type { CalendarEvent, CalendarTodo } from '$lib/types';
  import { getThemeColorOption, THEME_COLORS } from '$lib/types/themeCatalog';
  import {
    formatEventDateSpan,
    formatShortIsoDate,
    monthKeyFromIsoDate,
    validateCalendarEventDateTime,
  } from '$lib/utils/calendarDate';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';

  interface Props {
    event: CalendarEvent | null;
    draft: CalendarDraftEvent | null;
    onClose: () => void;
  }

  let { event, draft, onClose }: Props = $props();

  const calendar = useCalendarStore();

  let title = $state('');
  let startDate = $state('');
  let endDate = $state('');
  let startTime = $state('');
  let endTime = $state('');
  let color = $state('sky');
  let notes = $state('');

  let formError = $state<string | null>(null);
  let saveNotice = $state<string | null>(null);
  let isSaving = $state(false);
  let isDuplicating = $state(false);

  // Linked Todo inline creation state
  let newTodoTitle = $state('');
  let newTodoDueDate = $state('');
  let isAddingTodo = $state(false);

  // Inline safe-delete confirmation state
  let deleteConfirmOpen = $state(false);
  let deleteLinkedTodos = $state(false);
  let isDeleting = $state(false);
  let deleteError = $state<string | null>(null);

  let syncedEventId = $state<string | null>(null);
  let syncedUpdatedAt = $state<string | null>(null);
  let syncedDraftToken = $state<number | null>(null);
  let syncedTitle = $state('');
  let syncedStartDate = $state('');
  let syncedEndDate = $state('');
  let syncedStartTime = $state('');
  let syncedEndTime = $state('');
  let syncedColor = $state('sky');
  let syncedNotes = $state('');

  const isDraftMode = $derived(event === null && draft !== null);

  const linkedTodos = $derived.by((): CalendarTodo[] => {
    if (!event) {
      return [];
    }
    const items = calendar.todosByEventId.get(event.id) ?? [];
    return [...items].sort((a, b) => {
      const aDone = a.completedAt !== null ? 1 : 0;
      const bDone = b.completedAt !== null ? 1 : 0;
      if (aDone !== bDone) {
        return aDone - bDone;
      }
      if (a.dueDate && b.dueDate && a.dueDate !== b.dueDate) {
        return a.dueDate.localeCompare(b.dueDate);
      }
      if (a.dueDate && !b.dueDate) {
        return -1;
      }
      if (!a.dueDate && b.dueDate) {
        return 1;
      }
      return a.sortOrder - b.sortOrder || a.createdAt.localeCompare(b.createdAt);
    });
  });

  const linkedCompletedCount = $derived(
    linkedTodos.filter((todo) => todo.completedAt !== null).length
  );

  const isDirty = $derived.by(() => {
    if (isDraftMode) {
      return title.trim().length > 0;
    }
    if (!event) {
      return false;
    }
    return (
      title.trim() !== event.title ||
      startDate !== event.startDate ||
      endDate !== event.endDate ||
      startTime.trim() !== (event.startTime ?? '') ||
      endTime.trim() !== (event.endTime ?? '') ||
      color !== event.color ||
      notes.trim() !== (event.notes ?? '')
    );
  });

  const activeColorOption = $derived(getThemeColorOption(color));

  // Sync local form fields when switching to another event/draft, or on external live-sync when form has no unsaved local edits
  $effect(() => {
    const prevEventId = untrack(() => syncedEventId);
    const prevUpdatedAt = untrack(() => syncedUpdatedAt);
    const prevDraftToken = untrack(() => syncedDraftToken);

    if (event) {
      const switchingTarget = event.id !== prevEventId || prevDraftToken !== null;
      const updatedExternally = !switchingTarget && event.updatedAt !== prevUpdatedAt;

      if (!switchingTarget && !updatedExternally) {
        return;
      }

      const hasLocalEdits = untrack(
        () =>
          title.trim() !== syncedTitle ||
          startDate !== syncedStartDate ||
          endDate !== syncedEndDate ||
          startTime.trim() !== syncedStartTime ||
          endTime.trim() !== syncedEndTime ||
          color !== syncedColor ||
          notes.trim() !== syncedNotes
      );

      if (switchingTarget || !hasLocalEdits) {
        title = event.title;
        startDate = event.startDate;
        endDate = event.endDate;
        startTime = event.startTime ?? '';
        endTime = event.endTime ?? '';
        color = event.color;
        notes = event.notes ?? '';
        syncedTitle = event.title;
        syncedStartDate = event.startDate;
        syncedEndDate = event.endDate;
        syncedStartTime = event.startTime ?? '';
        syncedEndTime = event.endTime ?? '';
        syncedColor = event.color;
        syncedNotes = event.notes ?? '';
        formError = null;
        if (switchingTarget) {
          saveNotice = null;
          deleteConfirmOpen = false;
          deleteLinkedTodos = false;
          deleteError = null;
        }
      }

      syncedEventId = event.id;
      syncedUpdatedAt = event.updatedAt;
      syncedDraftToken = null;
    } else if (draft) {
      if (prevEventId === null && draft.token === prevDraftToken) {
        return;
      }

      title = draft.title;
      startDate = draft.startDate;
      endDate = draft.endDate;
      startTime = draft.startTime;
      endTime = draft.endTime;
      color = draft.color;
      notes = draft.notes;
      syncedTitle = draft.title;
      syncedStartDate = draft.startDate;
      syncedEndDate = draft.endDate;
      syncedStartTime = draft.startTime;
      syncedEndTime = draft.endTime;
      syncedColor = draft.color;
      syncedNotes = draft.notes;
      formError = null;
      saveNotice = null;
      deleteConfirmOpen = false;
      deleteLinkedTodos = false;
      deleteError = null;
      syncedEventId = null;
      syncedUpdatedAt = null;
      syncedDraftToken = draft.token;
    }
  });

  function validateForm(): string | null {
    if (!title.trim()) {
      return 'Event title is required.';
    }
    return validateCalendarEventDateTime({
      startDate,
      endDate,
      startTime,
      endTime,
    });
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
    const trimmedStartTime = startTime.trim();
    const trimmedEndTime = endTime.trim();
    const trimmedNotes = notes.trim();

    isSaving = true;
    try {
      if (isDraftMode) {
        const created = await calendar.createEvent({
          title: trimmedTitle,
          startDate,
          endDate,
          startTime: trimmedStartTime.length > 0 ? trimmedStartTime : null,
          endTime: trimmedEndTime.length > 0 ? trimmedEndTime : null,
          color,
          notes: trimmedNotes.length > 0 ? trimmedNotes : null,
        });
        if (created) {
          const monthKey = monthKeyFromIsoDate(created.startDate);
          if (monthKey) {
            calendar.setDisplayedMonth(monthKey);
          }
          calendar.selectEvent(created.id);
          calendar.announce(`Created event "${created.title}".`);
        } else {
          formError = calendar.errorMessage ?? 'Could not create Calendar Event.';
        }
      } else if (event) {
        const updated = await calendar.updateEvent({
          id: event.id,
          title: trimmedTitle,
          startDate,
          endDate,
          startTime: trimmedStartTime.length > 0 ? trimmedStartTime : null,
          clearStartTime: trimmedStartTime.length === 0,
          endTime: trimmedEndTime.length > 0 ? trimmedEndTime : null,
          clearEndTime: trimmedEndTime.length === 0,
          color,
          notes: trimmedNotes.length > 0 ? trimmedNotes : null,
          clearNotes: trimmedNotes.length === 0,
        });
        if (updated) {
          syncedEventId = updated.id;
          syncedUpdatedAt = updated.updatedAt;
          syncedDraftToken = null;
          title = updated.title;
          startDate = updated.startDate;
          endDate = updated.endDate;
          startTime = updated.startTime ?? '';
          endTime = updated.endTime ?? '';
          color = updated.color;
          notes = updated.notes ?? '';
          syncedTitle = updated.title;
          syncedStartDate = updated.startDate;
          syncedEndDate = updated.endDate;
          syncedStartTime = updated.startTime ?? '';
          syncedEndTime = updated.endTime ?? '';
          syncedColor = updated.color;
          syncedNotes = updated.notes ?? '';
          saveNotice = 'Saved';
          calendar.announce(`Saved changes to "${updated.title}".`);
        } else {
          formError = calendar.errorMessage ?? 'Could not save changes.';
        }
      }
    } finally {
      isSaving = false;
    }
  }

  async function handleAddLinkedTodo(submitEvent: SubmitEvent) {
    submitEvent.preventDefault();
    if (!event || isAddingTodo) {
      return;
    }
    const trimmed = newTodoTitle.trim();
    if (!trimmed) {
      return;
    }
    isAddingTodo = true;
    try {
      const created = await calendar.createTodo({
        title: trimmed,
        dueDate: newTodoDueDate.trim().length > 0 ? newTodoDueDate.trim() : null,
        eventId: event.id,
      });
      if (created) {
        newTodoTitle = '';
        newTodoDueDate = '';
        calendar.announce(`Added linked todo "${created.title}".`);
      }
    } finally {
      isAddingTodo = false;
    }
  }

  async function handleToggleLinkedTodo(todo: CalendarTodo) {
    await calendar.toggleTodoCompleted(todo.id);
  }

  async function handleDuplicate() {
    if (!event || isDuplicating) {
      return;
    }
    isDuplicating = true;
    try {
      const copy = await calendar.duplicateEvent(event.id);
      if (copy) {
        const monthKey = monthKeyFromIsoDate(copy.startDate);
        if (monthKey) {
          calendar.setDisplayedMonth(monthKey);
        }
        calendar.selectEvent(copy.id);
        calendar.announce(`Duplicated "${event.title}".`);
      }
    } finally {
      isDuplicating = false;
    }
  }

  async function handleConfirmDelete() {
    if (!event || isDeleting) {
      return;
    }
    deleteError = null;
    isDeleting = true;
    const deletedTitle = event.title;
    try {
      const ok = await calendar.deleteEvent({
        id: event.id,
        deleteLinkedTodos,
      });
      if (ok) {
        deleteConfirmOpen = false;
        calendar.announce(`Deleted event "${deletedTitle}".`);
      } else {
        deleteError = calendar.errorMessage ?? 'Could not delete Calendar Event.';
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
      deleteLinkedTodos = false;
      return;
    }
    onClose();
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  role="dialog"
  aria-label={isDraftMode ? 'New Calendar Event Inspector' : 'Calendar Event Inspector'}
  data-testid="calendar-event-inspector-drawer"
  class="lv-drawer-right-enter fixed inset-y-0 right-0 z-40 flex w-full max-w-md flex-col border-l border-slate-200 bg-white shadow-2xl"
>
  <!-- Inspector Header -->
  <header class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
    <div class="flex min-w-0 items-center gap-2">
      <span
        class="h-2.5 w-2.5 shrink-0 rounded-full {activeColorOption.swatchClass}"
        aria-hidden="true"
      ></span>
      <div class="min-w-0">
        <h2 class="truncate text-sm font-semibold text-slate-900">
          {isDraftMode ? 'New Calendar Event' : 'Calendar Event'}
        </h2>
        {#if !isDraftMode && event}
          <p class="truncate text-[11px] tabular-nums text-slate-500">
            {formatEventDateSpan(event.startDate, event.endDate)}
          </p>
        {/if}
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
        aria-label="Close event inspector"
        onclick={onClose}
        class="flex h-7 w-7 items-center justify-center rounded-lg text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <X class="h-4 w-4" />
      </button>
    </div>
  </header>

  <!-- Scrollable body -->
  <div class="flex-1 space-y-5 overflow-y-auto px-5 py-4">
    <form id="calendar-event-inspector-form" onsubmit={(e) => void handleSave(e)} class="space-y-4">
      <!-- Title -->
      <div>
        <label
          for="inspector-event-title"
          class="block text-xs font-medium text-slate-600"
        >
          Event title
        </label>
        <input
          id="inspector-event-title"
          type="text"
          bind:value={title}
          placeholder="e.g. Christmas Performance"
          class="mt-1 w-full rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm font-semibold text-slate-900 placeholder:font-normal placeholder:text-slate-400 transition focus:border-emerald-600 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
        />
      </div>

      <!-- Color Swatch Row -->
      <div>
        <span class="block text-xs font-medium text-slate-600">Color</span>
        <div
          class="mt-1.5 flex flex-wrap items-center gap-2"
          role="group"
          aria-label="Event color"
        >
          {#each THEME_COLORS as swatch (swatch.id)}
            {@const selected = color === swatch.id}
            <button
              type="button"
              aria-label={swatch.label}
              aria-pressed={selected}
              title={swatch.label}
              onclick={() => {
                color = swatch.id;
              }}
              class="flex h-6 w-6 items-center justify-center rounded-full transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-1 {selected
                ? 'ring-2 ring-slate-900 ring-offset-1'
                : 'hover:scale-110'}"
            >
              <span class="h-4 w-4 rounded-full {swatch.swatchClass}" aria-hidden="true"></span>
            </button>
          {/each}
        </div>
      </div>

      <!-- Date Span -->
      <div class="grid grid-cols-2 gap-3">
        <div>
          <label
            for="inspector-event-start-date"
            class="block text-xs font-medium text-slate-600"
          >
            Start date
          </label>
          <input
            id="inspector-event-start-date"
            type="date"
            value={startDate}
            oninput={(e) => {
              startDate = (e.currentTarget as HTMLInputElement).value;
              if (endDate < startDate) {
                endDate = startDate;
              }
            }}
            onchange={(e) => {
              startDate = (e.currentTarget as HTMLInputElement).value;
              if (endDate < startDate) {
                endDate = startDate;
              }
            }}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>
        <div>
          <label
            for="inspector-event-end-date"
            class="block text-xs font-medium text-slate-600"
          >
            End date
          </label>
          <input
            id="inspector-event-end-date"
            type="date"
            min={startDate}
            value={endDate}
            oninput={(e) => {
              endDate = (e.currentTarget as HTMLInputElement).value;
            }}
            onchange={(e) => {
              endDate = (e.currentTarget as HTMLInputElement).value;
            }}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-800 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
          />
        </div>
      </div>

      <!-- Optional Time -->
      <div>
        <div class="flex items-center justify-between">
          <span class="inline-flex items-center gap-1 text-xs font-medium text-slate-600">
            <Clock class="h-3.5 w-3.5 text-slate-400" aria-hidden="true" />
            <span>Time (optional, 24h HH:MM)</span>
          </span>
          {#if startTime.trim() || endTime.trim()}
            <button
              type="button"
              onclick={() => {
                startTime = '';
                endTime = '';
              }}
              class="text-[11px] font-medium text-slate-500 hover:text-slate-800"
            >
              Clear time
            </button>
          {/if}
        </div>
        <div class="mt-1 grid grid-cols-2 gap-3">
          <div>
            <label for="inspector-event-start-time" class="sr-only">Start time</label>
            <input
              id="inspector-event-start-time"
              type="text"
              inputmode="numeric"
              placeholder="All day (e.g. 15:00)"
              bind:value={startTime}
              class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
          <div>
            <label for="inspector-event-end-time" class="sr-only">End time</label>
            <input
              id="inspector-event-end-time"
              type="text"
              inputmode="numeric"
              placeholder="End (e.g. 18:00)"
              bind:value={endTime}
              class="w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
        </div>
      </div>

      <!-- Notes -->
      <div>
        <label for="inspector-event-notes" class="block text-xs font-medium text-slate-600">
          Notes
        </label>
        <textarea
          id="inspector-event-notes"
          rows={3}
          bind:value={notes}
          placeholder="Dress code, room number, parent arrival details…"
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
          disabled={isSaving || (!isDraftMode && !isDirty)}
          class="lv-press rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:cursor-not-allowed disabled:opacity-45"
        >
          {isSaving ? 'Saving…' : isDraftMode ? 'Create Event' : 'Save changes'}
        </button>
      </div>
    </form>

    <!-- Inline Linked Todos Section (saved events only) -->
    {#if !isDraftMode && event}
      <section aria-label="Linked Todos" class="border-t border-slate-200 pt-4">
        <div class="mb-2.5 flex items-center justify-between">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
            Linked Todos
          </h3>
          {#if linkedTodos.length > 0}
            <span
              data-testid="inspector-linked-todo-progress"
              class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600"
            >
              {linkedCompletedCount}/{linkedTodos.length}
            </span>
          {/if}
        </div>

        {#if linkedTodos.length > 0}
          <ul class="mb-3 space-y-1.5">
            {#each linkedTodos as todo (todo.id)}
              {@const isDone = todo.completedAt !== null}
              <li
                class="flex items-center gap-2 rounded-lg border border-slate-200/80 bg-slate-50/50 px-2.5 py-1.5"
              >
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={isDone}
                  aria-label="Toggle {todo.title}"
                  onclick={() => void handleToggleLinkedTodo(todo)}
                  class="flex h-4 w-4 shrink-0 items-center justify-center rounded border transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 {isDone
                    ? 'border-emerald-600 bg-emerald-600 text-white'
                    : 'border-slate-300 bg-white text-transparent hover:border-emerald-600'}"
                >
                  <Check class="h-3 w-3" strokeWidth={3} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  onclick={() => calendar.selectTodo(todo.id)}
                  class="min-w-0 flex-1 truncate text-left text-xs font-medium {isDone
                    ? 'text-slate-400 line-through'
                    : 'text-slate-800 hover:underline'}"
                >
                  {todo.title}
                </button>
                <span class="shrink-0 text-[11px] tabular-nums text-slate-500">
                  {todo.dueDate ? formatShortIsoDate(todo.dueDate) : 'No date'}
                </span>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="mb-3 text-xs text-slate-500">
            No Todos linked to this event yet. Linked Todos without a due date stay undated in No Date.
          </p>
        {/if}

        <!-- Inline + Add todo for this event -->
        <form onsubmit={(e) => void handleAddLinkedTodo(e)} class="space-y-2">
          <div class="flex items-center gap-1.5">
            <label for="inspector-add-linked-todo" class="sr-only">Add todo for this event</label>
            <input
              id="inspector-add-linked-todo"
              type="text"
              placeholder="+ Add todo for this event…"
              bind:value={newTodoTitle}
              class="min-w-0 flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
            <button
              type="submit"
              disabled={isAddingTodo || newTodoTitle.trim().length === 0}
              aria-label="Add linked todo"
              class="inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-45"
            >
              <Plus class="h-3.5 w-3.5" aria-hidden="true" />
              <span>Add</span>
            </button>
          </div>
          <div class="flex items-center gap-2">
            <label
              for="inspector-linked-todo-due-date"
              class="text-[11px] font-medium text-slate-500"
            >
              Linked todo due date (optional)
            </label>
            <input
              id="inspector-linked-todo-due-date"
              type="date"
              value={newTodoDueDate}
              oninput={(e) => {
                newTodoDueDate = (e.currentTarget as HTMLInputElement).value;
              }}
              onchange={(e) => {
                newTodoDueDate = (e.currentTarget as HTMLInputElement).value;
              }}
              class="rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] tabular-nums text-slate-700 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
            />
          </div>
        </form>
      </section>

      <!-- Delete Confirmation Banner -->
      {#if deleteConfirmOpen}
        <InlineConfirmBanner
          tone="danger"
          ariaLabel="Confirm delete Calendar Event"
          testId="calendar-event-delete-confirm"
          title="Delete {event.title}?"
          confirmLabel="Delete Event"
          busyLabel="Deleting…"
          isBusy={isDeleting}
          error={deleteError}
          onDismissError={() => {
            deleteError = null;
          }}
          onCancel={() => {
            deleteConfirmOpen = false;
            deleteLinkedTodos = false;
            deleteError = null;
          }}
          onConfirm={() => void handleConfirmDelete()}
        >
          {#if linkedTodos.length > 0}
            <span>
              This event has {linkedTodos.length} linked {linkedTodos.length === 1
                ? 'Todo'
                : 'Todos'}. By default, they will be kept as standalone Todos.
            </span>
            <label class="mt-2 flex cursor-pointer items-center gap-2 font-medium text-rose-950">
              <input
                type="checkbox"
                data-testid="delete-linked-todos-checkbox"
                bind:checked={deleteLinkedTodos}
                class="h-3.5 w-3.5 rounded border-rose-300 text-rose-600 focus:ring-rose-500"
              />
              <span>
                Also delete {linkedTodos.length} linked {linkedTodos.length === 1
                  ? 'Todo'
                  : 'Todos'}
              </span>
            </label>
          {:else}
            <span>This Calendar Event will be removed from this Vault.</span>
          {/if}
        </InlineConfirmBanner>
      {/if}
    {/if}
  </div>

  <!-- Inspector Footer Actions -->
  {#if !isDraftMode && event}
    <footer class="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
      <button
        type="button"
        onclick={() => void calendar.openTimetableForDate(event.startDate)}
        class="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600"
      >
        <CalendarDays class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
        <span>Open week in Timetable</span>
      </button>

      <div class="flex items-center gap-1.5">
        <button
          type="button"
          disabled={isDuplicating}
          onclick={() => void handleDuplicate()}
          class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 disabled:opacity-50"
        >
          <Copy class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Duplicate</span>
        </button>

        <button
          type="button"
          onclick={() => {
            deleteConfirmOpen = true;
            deleteLinkedTodos = false;
            deleteError = null;
          }}
          class="inline-flex items-center gap-1 rounded-lg border border-rose-200 bg-white px-2.5 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-500"
        >
          <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
          <span>Delete Event</span>
        </button>
      </div>
    </footer>
  {/if}
</div>
