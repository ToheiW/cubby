<script lang="ts">
  import {
    Calendar,
    Clock,
    Pencil,
    Quote,
    Star,
    Trash2,
    Trophy,
    Users,
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type { Observation } from '$lib/types';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import {
    buildObservedAtValue,
    formatObservationTime,
    splitObservedAtForEditor,
  } from '$lib/utils/dailyLogFormat';

  interface Props {
    observation: Observation;
    highlighted?: boolean;
    compact?: boolean;
    onSelectStudent?: (studentId: string) => void;
  }

  let {
    observation,
    highlighted = false,
    compact = false,
    onSelectStudent,
  }: Props = $props();

  const classroom = useClassroomStore();

  let card: HTMLElement;
  $effect(() => {
    if (highlighted && classroom.dailyLog.pendingObservationFocus === observation.id &&
        !classroom.dailyLog.isLoadingDailyLog && !classroom.dailyLog.dailyLogError) {
      classroom.dailyLog.pendingObservationFocus = null;
      card.focus({ preventScroll: true });
      card.scrollIntoView?.({ block: 'nearest' });
    }
  });

  let editing = $state(false);
  let confirmDelete = $state(false);
  let draftText = $state('');
  let draftQuote = $state(false);
  let draftMilestone = $state(false);
  let draftStarred = $state(false);
  let draftContext = $state('');
  let draftDate = $state('');
  let draftTime = $state('');
  let draftStudentIds = $state<string[]>([]);
  let draftDomainIds = $state<string[]>([]);
  let editError = $state<string | null>(null);
  let isSaving = $state(false);
  let isTogglingStar = $state(false);
  let editButtonEl = $state<HTMLButtonElement | null>(null);
  let deleteButtonEl = $state<HTMLButtonElement | null>(null);

  const students = $derived(
    observation.studentIds
      .map((id) => classroom.studentById.get(id))
      .filter((s): s is NonNullable<typeof s> => Boolean(s))
  );

  const domains = $derived(
    observation.domainIds
      .map((id) => classroom.domainById.get(id))
      .filter((d): d is NonNullable<typeof d> => Boolean(d))
  );

  const formattedTime = $derived(formatObservationTime(observation.observedAt));

  function startEditing() {
    const { date, time } = splitObservedAtForEditor(observation.observedAt);
    draftText = observation.rawText;
    draftQuote = observation.isQuote;
    draftMilestone = observation.isMilestone;
    draftStarred = observation.starred;
    draftContext = observation.contextText ?? '';
    draftDate = date;
    draftTime = time;
    draftStudentIds = [...observation.studentIds];
    draftDomainIds = [...observation.domainIds];
    editError = null;
    confirmDelete = false;
    editing = true;
  }

  function cancelEditing(restoreFocus: boolean = false) {
    editing = false;
    editError = null;
    if (restoreFocus) {
      void tick().then(() => {
        editButtonEl?.focus();
      });
    }
  }

  function cancelDeleteConfirm(restoreFocus: boolean = false) {
    confirmDelete = false;
    if (restoreFocus) {
      void tick().then(() => {
        deleteButtonEl?.focus();
      });
    }
  }

  function handleCardKeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') {
      return;
    }
    if (editing) {
      event.preventDefault();
      event.stopPropagation();
      cancelEditing(true);
    } else if (confirmDelete) {
      event.preventDefault();
      event.stopPropagation();
      cancelDeleteConfirm(true);
    }
  }

  function toggleDraftStudent(studentId: string) {
    if (draftStudentIds.includes(studentId)) {
      draftStudentIds = draftStudentIds.filter((id) => id !== studentId);
    } else {
      draftStudentIds = [...draftStudentIds, studentId];
    }
  }

  function toggleDraftDomain(domainId: string) {
    if (draftDomainIds.includes(domainId)) {
      draftDomainIds = draftDomainIds.filter((id) => id !== domainId);
    } else {
      draftDomainIds = [...draftDomainIds, domainId];
    }
  }

  async function saveEdit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = draftText.trim();
    if (!trimmed) {
      editError = 'Observation text cannot be empty.';
      return;
    }
    editError = null;
    isSaving = true;
    try {
      const trimmedContext = draftContext.trim();
      const observedAt = buildObservedAtValue(draftDate, draftTime);
      const updated = await classroom.dailyLog.updateObservation({
        id: observation.id,
        rawText: trimmed,
        studentIds: draftStudentIds,
        domainIds: draftDomainIds,
        isQuote: draftQuote,
        isMilestone: draftMilestone,
        starred: draftStarred,
        contextText: trimmedContext || null,
        clearContextText: trimmedContext.length === 0,
        observedAt: observedAt ?? undefined,
      });
      if (updated) {
        editing = false;
      } else if (classroom.errorMessage) {
        editError = classroom.errorMessage;
        classroom.clearError();
      }
    } finally {
      isSaving = false;
    }
  }

  async function handleQuickToggleStar() {
    if (isTogglingStar) {
      return;
    }
    isTogglingStar = true;
    try {
      await classroom.dailyLog.updateObservation({
        id: observation.id,
        starred: !observation.starred,
      });
    } finally {
      isTogglingStar = false;
    }
  }

  async function handleConfirmDelete() {
    isSaving = true;
    try {
      await classroom.dailyLog.deleteObservation(observation.id);
    } finally {
      isSaving = false;
      confirmDelete = false;
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<article
  bind:this={card}
  tabindex="-1"
  data-testid={`observation-card-${observation.id}`}
  onkeydown={handleCardKeydown}
  class="group rounded-2xl border bg-white transition {highlighted
    ? 'border-emerald-400 ring-2 ring-emerald-500/20'
    : 'border-slate-200/90 hover:border-slate-300'} {compact ? 'p-3' : 'px-4 py-3.5'}"
>
  {#if editing}
    <form onsubmit={saveEdit} class="flex flex-col gap-2.5">
      <textarea
        data-testid={`edit-observation-text-${observation.id}`}
        aria-label="Edit observation text"
        rows="3"
        bind:value={draftText}
        class="w-full resize-none rounded-xl border border-slate-200 bg-slate-50/40 px-3 py-2 text-sm text-slate-900 focus:border-emerald-500 focus:bg-white focus:outline-none focus:ring-2 focus:ring-emerald-500/20"
      ></textarea>

      <!-- Flags -->
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          aria-pressed={draftQuote}
          onclick={() => (draftQuote = !draftQuote)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium {draftQuote
            ? 'border-violet-300 bg-violet-50 text-violet-800'
            : 'border-slate-200 bg-white text-slate-600'}"
        >
          <Quote class="h-3 w-3" aria-hidden="true" />
          <span>Quote</span>
        </button>
        <button
          type="button"
          aria-pressed={draftMilestone}
          onclick={() => (draftMilestone = !draftMilestone)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium {draftMilestone
            ? 'border-amber-300 bg-amber-50 text-amber-800'
            : 'border-slate-200 bg-white text-slate-600'}"
        >
          <Trophy class="h-3 w-3" aria-hidden="true" />
          <span>Milestone</span>
        </button>
        <button
          type="button"
          aria-pressed={draftStarred}
          onclick={() => (draftStarred = !draftStarred)}
          class="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-xs font-medium {draftStarred
            ? 'border-amber-300 bg-amber-50 text-amber-800'
            : 'border-slate-200 bg-white text-slate-600'}"
        >
          <Star
            class="h-3 w-3 {draftStarred ? 'fill-amber-400 text-amber-500' : ''}"
            aria-hidden="true"
          />
          <span>Star</span>
        </button>

        <input
          type="text"
          aria-label="Edit context"
          placeholder="Context (optional)"
          bind:value={draftContext}
          class="min-w-[130px] flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs text-slate-800"
        />
      </div>

      <!-- Date & time -->
      <div class="flex flex-wrap items-center gap-2 text-xs text-slate-600">
        <label class="flex items-center gap-1">
          <Calendar class="h-3 w-3 text-slate-600" aria-hidden="true" />
          <input
            type="date"
            aria-label="Edit observation date"
            bind:value={draftDate}
            class="rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-xs text-slate-800"
          />
        </label>
        <label class="flex items-center gap-1">
          <Clock class="h-3 w-3 text-slate-600" aria-hidden="true" />
          <input
            type="time"
            aria-label="Edit observation time"
            bind:value={draftTime}
            class="rounded-lg border border-slate-200 bg-white px-2 py-0.5 text-xs text-slate-800"
          />
        </label>
      </div>

      <!-- Students picker -->
      {#if classroom.activeStudents.length > 0}
        <div class="flex flex-wrap items-center gap-1">
          <span class="mr-1 text-[10px] font-semibold uppercase tracking-wider text-slate-600">
            Students
          </span>
          {#each classroom.activeStudents as s (s.id)}
            {@const selected = draftStudentIds.includes(s.id)}
            <button
              type="button"
              aria-pressed={selected}
              onclick={() => toggleDraftStudent(s.id)}
              class="rounded-full border px-2 py-0.5 text-[11px] font-medium transition {selected
                ? 'border-emerald-300 bg-emerald-50 text-emerald-800'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              {s.shortName}
            </button>
          {/each}
        </div>
      {/if}

      <!-- Domains picker -->
      {#if classroom.learningDomains.length > 0}
        <div class="flex flex-wrap items-center gap-1">
          <span class="mr-1 text-[10px] font-semibold uppercase tracking-wider text-slate-600">
            Domains
          </span>
          {#each classroom.learningDomains as d (d.id)}
            {@const selected = draftDomainIds.includes(d.id)}
            <button
              type="button"
              aria-pressed={selected}
              onclick={() => toggleDraftDomain(d.id)}
              class="rounded-full border px-2 py-0.5 text-[11px] font-medium transition {selected
                ? 'border-slate-800 bg-slate-900 text-white'
                : 'border-slate-200 bg-white text-slate-600 hover:bg-slate-50'}"
            >
              #{d.name}
            </button>
          {/each}
        </div>
      {/if}

      {#if editError}
        <p role="alert" class="text-xs text-rose-600">{editError}</p>
      {/if}

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => cancelEditing(true)}
          class="rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-slate-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          data-testid={`save-observation-${observation.id}`}
          disabled={isSaving}
          class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-50"
        >
          {isSaving ? 'Saving…' : 'Save'}
        </button>
      </div>
    </form>
  {:else}
    <!-- Header meta: Students + Domains + Actions -->
    <div class="flex items-start justify-between gap-2">
      <div class="flex flex-wrap items-center gap-1.5">
        {#if students.length > 0}
          {#each students as student (student.id)}
            {@const color = getClassroomColorOption(student.avatarColor)}
            {#if onSelectStudent}
              <button
                type="button"
                data-testid={`obs-student-pill-${student.id}`}
                onclick={() => onSelectStudent(student.id)}
                class="inline-flex items-center rounded-full px-2 py-0.5 text-xs font-semibold transition hover:brightness-95 {color.badgeBgClass} {color.badgeTextClass}"
              >
                {student.shortName}
              </button>
            {:else}
              <span
                class="inline-flex items-center rounded-full px-2 py-0.5 text-xs font-semibold {color.badgeBgClass} {color.badgeTextClass}"
              >
                {student.shortName}
              </span>
            {/if}
          {/each}
        {:else}
          <span
            data-testid="obs-whole-class-badge"
            class="inline-flex items-center gap-1 rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600"
          >
            <Users class="h-3 w-3" aria-hidden="true" />
            <span>Whole Class</span>
          </span>
        {/if}

        {#each domains as domain (domain.id)}
          {@const color = getClassroomColorOption(domain.colorToken)}
          <span
            class="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium {color.badgeBgClass} {color.badgeTextClass}"
          >
            #{domain.name}
          </span>
        {/each}

        {#if observation.isMilestone}
          <span
            class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-semibold text-amber-800"
          >
            <Trophy class="h-3 w-3" aria-hidden="true" />
            <span>Milestone</span>
          </span>
        {/if}

        {#if observation.isQuote}
          <span
            class="inline-flex items-center gap-1 rounded-full bg-violet-100 px-2 py-0.5 text-[11px] font-semibold text-violet-800"
          >
            <Quote class="h-3 w-3" aria-hidden="true" />
            <span>Quote</span>
          </span>
        {/if}
      </div>

      <div class="flex shrink-0 items-center gap-1">
        {#if formattedTime}
          <span class="mr-1 text-[11px] tabular-nums text-slate-600">{formattedTime}</span>
        {/if}

        <button
          type="button"
          aria-label={observation.starred ? 'Unstar observation' : 'Star observation'}
          aria-pressed={observation.starred}
          disabled={isTogglingStar}
          onclick={() => void handleQuickToggleStar()}
          class="rounded-md p-1 transition disabled:opacity-60 {observation.starred
            ? 'text-amber-500 hover:bg-amber-50'
            : 'text-slate-300 opacity-0 hover:bg-slate-100 hover:text-slate-600 group-hover:opacity-100 focus:opacity-100'}"
        >
          <Star
            class="h-3.5 w-3.5 {observation.starred ? 'fill-amber-400' : ''}"
            aria-hidden="true"
          />
        </button>

        <button
          bind:this={editButtonEl}
          type="button"
          data-testid={`edit-observation-button-${observation.id}`}
          aria-label="Edit observation"
          onclick={startEditing}
          class="rounded-md p-1 text-slate-600 opacity-0 transition hover:bg-slate-100 hover:text-slate-700 group-hover:opacity-100 focus:opacity-100"
        >
          <Pencil class="h-3.5 w-3.5" aria-hidden="true" />
        </button>

        <button
          bind:this={deleteButtonEl}
          type="button"
          data-testid={`delete-observation-button-${observation.id}`}
          aria-label="Delete observation"
          onclick={() => (confirmDelete = !confirmDelete)}
          class="rounded-md p-1 text-slate-600 opacity-0 transition hover:bg-rose-50 hover:text-rose-600 group-hover:opacity-100 focus:opacity-100"
        >
          <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </div>
    </div>

    <!-- Prose body -->
    <p
      class="mt-2 whitespace-pre-wrap text-sm leading-relaxed text-slate-800 {observation.isQuote
        ? 'italic text-slate-900'
        : ''}"
    >
      {observation.rawText}
    </p>

    {#if observation.contextText}
      <p class="mt-1.5 text-xs text-slate-500">
        <span class="font-medium text-slate-600">Context:</span>
        {observation.contextText}
      </p>
    {/if}

    {#if confirmDelete}
      <div
        role="alertdialog"
        aria-label="Confirm delete observation"
        data-testid={`confirm-delete-observation-${observation.id}`}
        class="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-900"
      >
        <span class="font-medium">Delete this Observation permanently?</span>
        <div class="flex items-center gap-1.5">
          <button
            type="button"
            onclick={() => cancelDeleteConfirm(true)}
            class="rounded-lg border border-rose-200 bg-white px-2.5 py-1 font-medium text-slate-700 hover:bg-slate-50"
          >
            Cancel
          </button>
          <button
            type="button"
            data-testid={`confirm-delete-observation-yes-${observation.id}`}
            disabled={isSaving}
            onclick={() => void handleConfirmDelete()}
            class="rounded-lg bg-rose-600 px-2.5 py-1 font-semibold text-white hover:bg-rose-700 disabled:opacity-50"
          >
            Delete
          </button>
        </div>
      </div>
    {/if}
  {/if}
</article>
