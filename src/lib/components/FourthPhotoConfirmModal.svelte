<script lang="ts">
  import { AlertTriangle, X } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { focusTrap } from '$lib/utils/focusTrap';

  const classroom = useClassroomStore();
  const reports = classroom.semesterReports;

  const pending = $derived(reports.pendingFourthPhoto);

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!pending) {
      return;
    }
    if (event.key === 'Escape' && !reports.isMutating) {
      event.preventDefault();
      event.stopPropagation();
      reports.cancelFourthPhoto();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#if pending}
  <div
    class="lv-backdrop-enter fixed inset-0 z-[60] flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="fourth-photo-confirm-title"
      data-testid="fourth-photo-confirm-modal"
      tabindex="-1"
      class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
    >
      <div class="flex items-start justify-between gap-3">
        <div class="flex items-start gap-3">
          <span
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-amber-100 text-amber-700"
          >
            <AlertTriangle class="h-4 w-4" aria-hidden="true" />
          </span>
          <div>
            <h3 id="fourth-photo-confirm-title" class="text-sm font-semibold text-slate-900">
              Add 4th photo to “{pending.activityName}”?
            </h3>
            <p class="mt-1 text-xs leading-relaxed text-slate-600">
              <strong>{pending.studentName}</strong> already has {pending.currentCount} photos
              selected in this Activity. Semester photo reports are <strong>Ready</strong> with 2–3
              photos per Activity — adding a 4th photo will mark the report <strong>Not Ready</strong>
              and clear any <strong>Done ✓</strong> sign-off until trimmed back to 2–3.
            </p>
          </div>
        </div>

        <button
          type="button"
          aria-label="Cancel"
          disabled={reports.isMutating}
          onclick={() => reports.cancelFourthPhoto()}
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-100 hover:text-slate-700 disabled:opacity-50"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="mt-5 flex items-center justify-end gap-2">
        <button
          type="button"
          data-testid="cancel-fourth-photo-button"
          disabled={reports.isMutating}
          onclick={() => reports.cancelFourthPhoto()}
          class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100 disabled:opacity-50"
        >
          Cancel
        </button>
        <button
          type="button"
          data-testid="confirm-fourth-photo-button"
          disabled={reports.isMutating}
          onclick={() => void reports.confirmFourthPhoto()}
          class="rounded-xl bg-amber-600 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-amber-700 disabled:opacity-50"
        >
          {reports.isMutating ? 'Adding…' : 'Add 4th Photo'}
        </button>
      </div>
    </div>
  </div>
{/if}
