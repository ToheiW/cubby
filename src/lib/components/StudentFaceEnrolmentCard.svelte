<script lang="ts">
  import { AlertTriangle, Check, Plus, ScanFace, ShieldOff, Trash2, X } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import type {
    EnrolmentImageInspection,
    Student,
    StudentFaceReferenceItem,
  } from '$lib/types';
  import {
    FACE_GALLERY_CAP,
    faceBoxCropStyle,
    faceBoxOverlayStyle,
  } from '$lib/types/classroomCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import CachedPhotoImage from './CachedPhotoImage.svelte';

  interface Props {
    student: Student;
    faceReferences: StudentFaceReferenceItem[];
  }

  let { student, faceReferences }: Props = $props();

  const classroom = useClassroomStore();

  let feedbackError = $state<string | null>(null);
  let inspecting = $state(false);
  let pendingMultiFace = $state<{
    inspection: EnrolmentImageInspection;
    previewUrl: string;
    selectedIndex: number | null;
  } | null>(null);

  // Explicit permanent-unlink confirmation modal:
  // 'forget' keeps consent flag as-is and forgets all face data;
  // 'revoke' disables face_consent and forgets all face data.
  let confirmMode = $state<'forget' | 'revoke' | null>(null);

  // Enrolment preview data URLs cached per reference ID (never via Tauri asset protocol).
  let enrolmentPreviewByRefId = $state<Record<string, string>>({});

  // Reset transient state and cached biometric previews when switching students or Vaults.
  $effect(() => {
    void student.id;
    void classroom.getVaultGeneration();
    feedbackError = null;
    pendingMultiFace = null;
    confirmMode = null;
    enrolmentPreviewByRefId = {};
  });

  // Load explicit data URL previews for enrolment-backed references without self-tracking churn.
  $effect(() => {
    const enrolmentIds = faceReferences
      .filter((ref) => ref.enrolmentRelativePath !== null)
      .map((ref) => ref.id);
    const enrolmentIdSet = new Set(enrolmentIds);
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    let cancelled = false;

    const existing = untrack(() => enrolmentPreviewByRefId);
    const existingKeys = Object.keys(existing);
    if (existingKeys.some((id) => !enrolmentIdSet.has(id))) {
      const pruned: Record<string, string> = {};
      for (const [id, url] of Object.entries(existing)) {
        if (enrolmentIdSet.has(id)) {
          pruned[id] = url;
        }
      }
      enrolmentPreviewByRefId = pruned;
    }

    for (const refId of enrolmentIds) {
      if (untrack(() => enrolmentPreviewByRefId[refId])) {
        continue;
      }
      void classroom.loadFaceEnrolmentPreviewDataUrl(refId).then((url) => {
        if (
          cancelled ||
          !url ||
          student.id !== targetStudentId ||
          classroom.getVaultGeneration() !== generation
        ) {
          return;
        }
        enrolmentPreviewByRefId = { ...untrack(() => enrolmentPreviewByRefId), [refId]: url };
      });
    }

    return () => {
      cancelled = true;
    };
  });

  const galleryFull = $derived(faceReferences.length >= FACE_GALLERY_CAP);

  async function handleConsentToggle() {
    feedbackError = null;
    if (!student.faceConsent) {
      const targetStudentId = student.id;
      const generation = classroom.getVaultGeneration();
      const updated = await classroom.setStudentFaceConsent(targetStudentId, true);
      if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
        return;
      }
      if (!updated && classroom.errorMessage) {
        feedbackError = classroom.errorMessage;
        classroom.clearError();
      }
    } else {
      // Revoking consent permanently unlinks enrolments and forgets face data — confirm explicitly.
      confirmMode = 'revoke';
    }
  }

  async function handleAddEnrolmentPhoto() {
    feedbackError = null;
    pendingMultiFace = null;
    inspecting = true;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();

    try {
      const picked = await classroom.pickAndInspectEnrolmentPhoto();
      if (!picked || student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
        return;
      }

      const { inspection, previewUrl } = picked;
      if (inspection.candidates.length === 0) {
        feedbackError =
          'No face detected in this photo. Choose a clear, front-facing portrait (width ≥ 80px, score ≥ 0.80, sharpness ≥ 40.0).';
        return;
      }

      if (inspection.candidates.length === 1) {
        const only = inspection.candidates[0];
        if (!only.passesQualityGate) {
          feedbackError =
            only.feedbackMessage ??
            'This portrait did not meet enrolment quality requirements (width ≥ 80px, score ≥ 0.80, sharpness ≥ 40.0).';
          return;
        }
        const committed = await classroom.commitEnrolmentFaceReference(
          targetStudentId,
          inspection.sourcePath,
          only.index
        );
        if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
          return;
        }
        if (!committed && classroom.errorMessage) {
          feedbackError = classroom.errorMessage;
          classroom.clearError();
        }
        return;
      }

      // Multiple faces detected -> open inline multi-face crop picker!
      pendingMultiFace = {
        inspection,
        previewUrl,
        selectedIndex: inspection.recommendedFaceIndex,
      };
    } catch (err) {
      if (student.id === targetStudentId && classroom.getVaultGeneration() === generation) {
        feedbackError = err instanceof Error ? err.message : String(err);
      }
    } finally {
      if (student.id === targetStudentId && classroom.getVaultGeneration() === generation) {
        inspecting = false;
      }
    }
  }

  async function handleCommitSelectedMultiFace() {
    if (!pendingMultiFace || pendingMultiFace.selectedIndex === null) {
      return;
    }
    const candidate = pendingMultiFace.inspection.candidates[pendingMultiFace.selectedIndex];
    if (!candidate) {
      return;
    }
    if (!candidate.passesQualityGate) {
      feedbackError =
        candidate.feedbackMessage ??
        'Selected face did not meet enrolment quality requirements (width ≥ 80px, score ≥ 0.80, sharpness ≥ 40.0).';
      return;
    }

    feedbackError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const committed = await classroom.commitEnrolmentFaceReference(
      targetStudentId,
      pendingMultiFace.inspection.sourcePath,
      candidate.index
    );
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (committed) {
      pendingMultiFace = null;
    } else if (classroom.errorMessage) {
      feedbackError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleRemoveReference(referenceId: string) {
    feedbackError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const ok = await classroom.deleteFaceReference(referenceId);
    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    if (!ok && classroom.errorMessage) {
      feedbackError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleConfirmPrivacyAction() {
    const mode = confirmMode;
    if (!mode) {
      return;
    }
    feedbackError = null;
    const targetStudentId = student.id;
    const generation = classroom.getVaultGeneration();
    const ok =
      mode === 'revoke'
        ? (await classroom.setStudentFaceConsent(targetStudentId, false)) !== null
        : (await classroom.forgetStudentFaceData(targetStudentId)) !== null;

    if (student.id !== targetStudentId || classroom.getVaultGeneration() !== generation) {
      return;
    }
    confirmMode = null;
    pendingMultiFace = null;
    if (!ok && classroom.errorMessage) {
      feedbackError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  function resolveRefImageUrl(ref: StudentFaceReferenceItem): string {
    if (ref.enrolmentRelativePath) {
      return enrolmentPreviewByRefId[ref.id] ?? '';
    }
    if (ref.photoRelativePath) {
      return classroom.photos.resolveMediaUrl(ref.photoRelativePath);
    }
    return '';
  }

  function handleConfirmKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && !classroom.isMutating) {
      event.preventDefault();
      event.stopPropagation();
      confirmMode = null;
    }
  }
</script>

<section
  data-testid="student-face-enrolment-card"
  class="space-y-3.5 rounded-2xl border border-slate-200 bg-slate-50/70 p-4"
>
  <!-- Header & opt-in toggle -->
  <div class="flex items-start justify-between gap-3">
    <div class="min-w-0">
      <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-900">
        <ScanFace class="h-4 w-4 text-emerald-600" aria-hidden="true" />
        <span>On-Device Face Matching</span>
      </div>
      <p class="mt-0.5 text-[11px] leading-relaxed text-slate-500">
        Opt-in per student. Face embeddings stay on this device only and never sync to
        <code class="font-mono text-[10px]">vault.db</code>.
      </p>
    </div>

    <button
      type="button"
      role="switch"
      aria-checked={student.faceConsent}
      aria-label="On-device face matching consent for {student.shortName}"
      data-testid="student-face-consent-toggle"
      disabled={classroom.isMutating || inspecting}
      onclick={() => void handleConsentToggle()}
      class="relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-600 focus-visible:ring-offset-2 disabled:opacity-50 {student.faceConsent
        ? 'bg-emerald-600'
        : 'bg-slate-300'}"
    >
      <span
        class="inline-block h-3.5 w-3.5 transform rounded-full bg-white shadow-xs transition-transform {student.faceConsent
          ? 'translate-x-4.5'
          : 'translate-x-1'}"
      ></span>
    </button>
  </div>

  {#if feedbackError}
    <div
      role="alert"
      data-testid="enrolment-feedback-alert"
      class="rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs font-medium text-rose-700"
    >
      {feedbackError}
    </div>
  {/if}

  {#if !student.faceConsent}
    <p class="text-[11px] text-slate-500">
      Consent is off. {student.shortName} is excluded from on-device face matching and holds zero cached
      face embeddings.
    </p>
  {:else}
    <!-- Reference Gallery Header -->
    <div class="flex items-center justify-between gap-2 border-t border-slate-200/80 pt-3">
      <div>
        <div
          data-testid="reference-gallery-count"
          class="text-xs font-semibold text-slate-800 tabular-nums"
        >
          Reference Gallery · {faceReferences.length} / {FACE_GALLERY_CAP}
        </div>
        <p class="text-[10px] text-slate-500">
          Requires front-facing face (width ≥ 80px, score ≥ 0.80, sharpness ≥ 40.0).
        </p>
      </div>
      <button
        type="button"
        data-testid="add-enrolment-photo-button"
        disabled={classroom.isMutating || inspecting || galleryFull}
        onclick={() => void handleAddEnrolmentPhoto()}
        class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-[11px] font-semibold text-slate-700 shadow-2xs transition hover:bg-slate-50 disabled:opacity-50"
      >
        <Plus class="h-3.5 w-3.5" aria-hidden="true" />
        <span>{inspecting ? 'Checking…' : 'Add Enrolment Photo'}</span>
      </button>
    </div>

    <!-- Inline Multi-Face Crop Picker -->
    {#if pendingMultiFace}
      <div
        data-testid="enrolment-face-picker"
        class="space-y-3 rounded-xl border border-emerald-200 bg-white p-3 shadow-xs"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="text-xs font-semibold text-slate-900">
            Multiple faces detected — choose {student.shortName}
          </div>
          <button
            type="button"
            aria-label="Cancel face picker"
            onclick={() => (pendingMultiFace = null)}
            class="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-600"
          >
            <X class="h-3.5 w-3.5" />
          </button>
        </div>

        {#if pendingMultiFace.previewUrl}
          <div class="relative mx-auto max-h-48 w-full overflow-hidden rounded-lg bg-slate-900">
            <img
              src={pendingMultiFace.previewUrl}
              alt="Enrolment portrait candidate preview"
              class="mx-auto max-h-48 w-full object-contain"
            />
            {#each pendingMultiFace.inspection.candidates as cand (cand.index)}
              {@const selected = pendingMultiFace.selectedIndex === cand.index}
              <button
                type="button"
                aria-label="Select face {cand.index + 1}"
                data-testid="enrolment-face-box-{cand.index}"
                onclick={() => {
                  if (pendingMultiFace) {
                    pendingMultiFace = { ...pendingMultiFace, selectedIndex: cand.index };
                    feedbackError = cand.passesQualityGate ? null : (cand.feedbackMessage ?? null);
                  }
                }}
                style={faceBoxOverlayStyle(cand.faceBox)}
                class="absolute rounded border-2 transition {selected
                  ? 'border-emerald-400 bg-emerald-400/20'
                  : cand.passesQualityGate
                    ? 'border-white/80 hover:border-emerald-300'
                    : 'border-rose-400/80 bg-rose-500/15'}"
              >
                <span
                  class="absolute -top-2 -left-1 rounded bg-slate-900/85 px-1 text-[10px] font-bold text-white"
                >
                  {cand.index + 1}
                </span>
              </button>
            {/each}
          </div>
        {/if}

        <div class="space-y-1.5">
          {#each pendingMultiFace.inspection.candidates as cand (cand.index)}
            {@const selected = pendingMultiFace.selectedIndex === cand.index}
            <button
              type="button"
              data-testid="enrolment-face-option-{cand.index}"
              aria-pressed={selected}
              onclick={() => {
                if (pendingMultiFace) {
                  pendingMultiFace = { ...pendingMultiFace, selectedIndex: cand.index };
                  feedbackError = cand.passesQualityGate ? null : (cand.feedbackMessage ?? null);
                }
              }}
              class="flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left text-[11px] transition {selected
                ? 'border-emerald-500 bg-emerald-50/70 text-emerald-950'
                : 'border-slate-200 bg-slate-50 text-slate-700 hover:bg-slate-100'}"
            >
              <span class="font-medium">
                Face {cand.index + 1} ({Math.round(cand.pixelWidth)}px · {Math.round(cand.score * 100)}%)
              </span>
              {#if cand.passesQualityGate}
                <span
                  class="inline-flex items-center gap-0.5 rounded-full bg-emerald-100 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-800"
                >
                  <Check class="h-2.5 w-2.5" aria-hidden="true" />
                  <span>Good quality</span>
                </span>
              {:else}
                <span
                  class="rounded-full bg-rose-100 px-1.5 py-0.5 text-[10px] font-semibold text-rose-700"
                >
                  {cand.feedbackMessage ?? 'Below quality gate'}
                </span>
              {/if}
            </button>
          {/each}
        </div>

        <div class="flex items-center justify-end gap-2">
          <button
            type="button"
            onclick={() => (pendingMultiFace = null)}
            class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-slate-100"
          >
            Cancel
          </button>
          <button
            type="button"
            data-testid="confirm-enrolment-face-pick-button"
            disabled={classroom.isMutating ||
              pendingMultiFace.selectedIndex === null ||
              !pendingMultiFace.inspection.candidates[pendingMultiFace.selectedIndex]
                ?.passesQualityGate}
            onclick={() => void handleCommitSelectedMultiFace()}
            class="rounded-lg bg-slate-900 px-3 py-1 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-45"
          >
            Use Selected Face
          </button>
        </div>
      </div>
    {/if}

    <!-- 20-Slot Reference Gallery Grid -->
    {#if faceReferences.length === 0}
      <div
        data-testid="reference-gallery-empty"
        class="rounded-xl border border-dashed border-slate-300 bg-white px-3 py-4 text-center text-[11px] text-slate-500"
      >
        Add 1–3 clear enrolment portraits to start recognizing {student.shortName} in Photo Activities.
      </div>
    {:else}
      <div
        data-testid="reference-gallery-grid"
        class="grid grid-cols-4 gap-2"
      >
        {#each faceReferences as ref (ref.id)}
          {@const isEnrolment = ref.enrolmentRelativePath !== null}
          {@const thumbUrl = resolveRefImageUrl(ref)}
          <div
            data-testid="face-reference-card-{ref.id}"
            data-origin={isEnrolment ? 'enrolment' : 'from-photo'}
            class="group relative overflow-hidden rounded-xl border border-slate-200 bg-white"
          >
            <div class="relative aspect-square w-full overflow-hidden bg-slate-100">
              {#if thumbUrl}
                {#if isEnrolment}
                  <img
                    src={thumbUrl}
                    alt="Enrolment reference"
                    style={faceBoxCropStyle(ref.faceBox)}
                    class="h-full w-full object-cover"
                  />
                {:else}
                  <CachedPhotoImage
                    relativePath={ref.photoRelativePath}
                    fallbackUrl={thumbUrl}
                    alt="Accepted photo reference"
                    bucket="thumbnail"
                    eager
                    imgStyle={faceBoxCropStyle(ref.faceBox)}
                    imgClass="h-full w-full object-cover"
                  />
                {/if}
              {:else}
                <div class="flex h-full items-center justify-center text-[10px] text-slate-400">
                  Ref
                </div>
              {/if}

              <button
                type="button"
                data-testid="remove-face-reference-{ref.id}"
                aria-label="Remove reference"
                disabled={classroom.isMutating}
                onclick={() => void handleRemoveReference(ref.id)}
                class="absolute top-1 right-1 flex h-5 w-5 items-center justify-center rounded-full bg-slate-900/75 text-white opacity-85 transition hover:bg-rose-600 group-hover:opacity-100 disabled:opacity-40"
              >
                <X class="h-3 w-3" />
              </button>
            </div>

            <div class="px-1.5 py-1 text-center">
              <span
                class="inline-block rounded-full px-1.5 py-0.5 text-[9px] font-semibold {isEnrolment
                  ? 'bg-indigo-50 text-indigo-700'
                  : 'bg-emerald-50 text-emerald-700'}"
              >
                {isEnrolment ? 'Enrolment' : 'From photo'}
              </span>
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <!-- Forget Face Data action -->
    <div class="flex items-center justify-between gap-2 border-t border-slate-200/80 pt-3">
      <span class="text-[11px] text-slate-500">
        Permanent biometric removal (never uses macOS Trash).
      </span>
      <button
        type="button"
        data-testid="forget-face-data-button"
        disabled={classroom.isMutating}
        onclick={() => (confirmMode = 'forget')}
        class="inline-flex shrink-0 items-center gap-1 rounded-lg border border-rose-200 bg-white px-2.5 py-1.5 text-[11px] font-semibold text-rose-700 transition hover:bg-rose-50 disabled:opacity-50"
      >
        <ShieldOff class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Forget face data…</span>
      </button>
    </div>
  {/if}
</section>

{#if confirmMode}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    role="presentation"
    onkeydown={handleConfirmKeydown}
    class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
  >
    <div
      use:focusTrap={{ trap: true }}
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="forget-face-data-title"
      data-testid="forget-face-data-dialog"
      tabindex="-1"
      class="lv-modal-enter w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl"
    >
      <div class="flex items-start gap-3">
        <div
          class="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-100 text-rose-700"
        >
          <AlertTriangle class="h-5 w-5" aria-hidden="true" />
        </div>
        <div class="min-w-0">
          <h3 id="forget-face-data-title" class="text-sm font-semibold text-slate-900">
            {confirmMode === 'revoke'
              ? `Disable face matching & forget data for ${student.shortName}?`
              : `Forget face data for ${student.shortName}?`}
          </h3>
          <p class="mt-1.5 text-xs leading-relaxed text-slate-600">
            Managed enrolment portraits under <code class="font-mono text-[11px]"
              >classroom_photos/enrolments/</code
            > will be <strong>permanently unlinked</strong> (never moved to macOS Trash). Their
            Reference Gallery will be cleared, face-bound Photo Tags will be demoted to
            <em>was a face tag</em>, and cached embeddings will be purged locally and on paired
            devices after sync.
          </p>
          <p class="mt-1.5 text-xs font-medium text-slate-700">
            Manual photo counts, coverage, and semester photo reports stay completely untouched.
          </p>
        </div>
      </div>

      <div class="mt-4 flex items-center justify-end gap-2">
        <button
          type="button"
          disabled={classroom.isMutating}
          onclick={() => (confirmMode = null)}
          class="rounded-xl px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-100"
        >
          Cancel
        </button>
        <button
          type="button"
          data-testid="confirm-forget-face-data-button"
          disabled={classroom.isMutating}
          onclick={() => void handleConfirmPrivacyAction()}
          class="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-rose-700 disabled:opacity-50"
        >
          <Trash2 class="h-3.5 w-3.5" aria-hidden="true" />
          <span>
            {confirmMode === 'revoke' ? 'Disable & Forget Permanently' : 'Forget Face Data'}
          </span>
        </button>
      </div>
    </div>
  </div>
{/if}
