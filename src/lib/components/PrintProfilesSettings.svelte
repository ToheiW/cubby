<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    Copy,
    Info,
    Pencil,
    Plus,
    Printer,
    Trash2,
  } from 'lucide-svelte';
  import { onDestroy, tick } from 'svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import type { PrintProfileDraftSeed } from '$lib/context/shellModals';
  import type {
    ColorMode,
    DuplexMode,
    PaperSize,
    PaperSource,
    PrintProfile,
    ScalingMode,
  } from '$lib/types';
  import {
    COLOR_MODE_OPTIONS,
    DUPLEX_MODE_OPTIONS,
    formatColorMode,
    formatCopies,
    formatDuplexMode,
    formatPaperSize,
    formatPaperSource,
    formatPrintProfileSummary,
    formatScalingMode,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
  } from '$lib/utils/printSettingsFormat';
  import { validateCopies } from '$lib/utils/printValidation';
  import InlineConfirmBanner from './InlineConfirmBanner.svelte';
  import { tryUseSettingsTabGuard } from './SettingsModal.svelte';

  interface Props {
    initialProfileDraft?: PrintProfileDraftSeed | null;
    onConsumeInitialProfileDraft?: () => void;
  }

  let { initialProfileDraft = null, onConsumeInitialProfileDraft }: Props = $props();

  const vaultStore = useVaultStore();
  const registerTabGuard = tryUseSettingsTabGuard();
  let lastConsumedDraft: PrintProfileDraftSeed | null = null;

  type FormMode = 'create' | 'edit' | null;

  interface ProfileDraft {
    name: string;
    paperSize: PaperSize;
    paperSource: PaperSource;
    copiesText: string;
    colorMode: ColorMode;
    duplexMode: DuplexMode;
    scalingMode: ScalingMode;
  }

  interface StarterTemplate {
    id: string;
    name: string;
    description: string;
    paperSize: PaperSize;
    paperSource: PaperSource;
    copies: number;
    colorMode: ColorMode;
    duplexMode: DuplexMode;
    scalingMode: ScalingMode;
  }

  const STARTER_TEMPLATES: StarterTemplate[] = [
    {
      id: 'class-worksheet',
      name: 'Class Worksheet',
      description: 'A4 · 20 copies · Grayscale · Two-sided',
      paperSize: 'a4',
      paperSource: 'auto',
      copies: 20,
      colorMode: 'grayscale',
      duplexMode: 'twoSidedLongEdge',
      scalingMode: 'actualSize',
    },
    {
      id: 'a3-color-poster',
      name: 'A3 Color Poster',
      description: 'A3 · 1 copy · Color · Fit to page',
      paperSize: 'a3',
      paperSource: 'auto',
      copies: 1,
      colorMode: 'color',
      duplexMode: 'oneSided',
      scalingMode: 'fitToPage',
    },
    {
      id: 'cardstock-flashcards',
      name: 'Cardstock Flashcards',
      description: 'A4 · 1 copy · Color · Bypass Tray',
      paperSize: 'a4',
      paperSource: 'bypassTray',
      copies: 1,
      colorMode: 'color',
      duplexMode: 'oneSided',
      scalingMode: 'actualSize',
    },
  ];

  const EMPTY_DRAFT: ProfileDraft = {
    name: '',
    paperSize: 'a4',
    paperSource: 'auto',
    copiesText: '1',
    colorMode: 'color',
    duplexMode: 'oneSided',
    scalingMode: 'actualSize',
  };

  let formMode = $state<FormMode>(null);
  let editingId = $state<string | null>(null);
  let name = $state('');
  let paperSize = $state<PaperSize>('a4');
  let paperSource = $state<PaperSource>('auto');
  let copiesText = $state('1');
  let colorMode = $state<ColorMode>('color');
  let duplexMode = $state<DuplexMode>('oneSided');
  let scalingMode = $state<ScalingMode>('actualSize');
  let baselineDraft = $state<ProfileDraft>({ ...EMPTY_DRAFT });

  let nameError = $state<string | null>(null);
  let copiesError = $state<string | null>(null);
  let formError = $state<string | null>(null);
  let isSubmitting = $state(false);

  let confirmDiscardOpen = $state(false);
  let pendingActionAfterDiscard = $state<
    | { type: 'close' }
    | { type: 'delete'; profileId: string }
    | { type: 'edit'; profile: PrintProfile }
    | { type: 'duplicate'; profile: PrintProfile }
    | null
  >(null);

  let deletingProfileId = $state<string | null>(null);
  let deleteError = $state<string | null>(null);
  let isDeleting = $state(false);

  let statusMessage = $state<string | null>(null);
  let highlightedProfileId = $state<string | null>(null);
  let statusTimer: ReturnType<typeof setTimeout> | null = null;
  let highlightTimer: ReturnType<typeof setTimeout> | null = null;

  let formEl = $state<HTMLFormElement | null>(null);
  let nameInputEl = $state<HTMLInputElement | null>(null);
  let copiesInputEl = $state<HTMLInputElement | null>(null);
  let discardConfirmRef: InlineConfirmBanner | null = $state(null);
  let deleteConfirmRef: InlineConfirmBanner | null = $state(null);
  let headerNewBtnEl = $state<HTMLButtonElement | null>(null);
  let emptyNewBtnEl = $state<HTMLButtonElement | null>(null);

  let lastFormTriggerEl: HTMLElement | null = null;
  let lastDeleteTriggerEl: HTMLElement | null = null;

  const editingProfile = $derived(
    editingId ? (vaultStore.printProfiles.find((p) => p.id === editingId) ?? null) : null
  );

  const deletingProfile = $derived(
    deletingProfileId
      ? (vaultStore.printProfiles.find((p) => p.id === deletingProfileId) ?? null)
      : null
  );

  const isDirty = $derived.by(() => {
    if (formMode === null) {
      return false;
    }
    return (
      name.trim() !== baselineDraft.name.trim() ||
      paperSize !== baselineDraft.paperSize ||
      paperSource !== baselineDraft.paperSource ||
      copiesText.trim() !== baselineDraft.copiesText.trim() ||
      colorMode !== baselineDraft.colorMode ||
      duplexMode !== baselineDraft.duplexMode ||
      scalingMode !== baselineDraft.scalingMode
    );
  });

  const livePreviewSummary = $derived.by(() => {
    const copiesValidation = validateCopies(copiesText);
    if (copiesValidation.valid) {
      return formatPrintProfileSummary({
        paperSize,
        paperSource,
        copies: copiesValidation.copies,
        colorMode,
        duplexMode,
        scalingMode,
      });
    }
    return [
      formatPaperSize(paperSize),
      '— copies',
      formatColorMode(colorMode),
      formatDuplexMode(duplexMode),
      formatPaperSource(paperSource),
      formatScalingMode(scalingMode),
    ].join(' · ');
  });

  // If the targeted profile disappears externally (e.g., via MCP), clear stale form/delete state
  $effect(() => {
    if (deletingProfileId && !deletingProfile) {
      deletingProfileId = null;
      deleteError = null;
    }
  });

  $effect(() => {
    if (formMode === 'edit' && editingId && !editingProfile) {
      forceDiscardForm();
    }
  });

  $effect(() => {
    if (initialProfileDraft && initialProfileDraft !== lastConsumedDraft) {
      lastConsumedDraft = initialProfileDraft;
      lastFormTriggerEl = captureActiveElement();
      deletingProfileId = null;
      deleteError = null;
      formMode = 'create';
      editingId = null;
      const trimmedName = initialProfileDraft.name?.trim() ?? '';
      const suggestedName = trimmedName ? buildUniqueName(trimmedName) : '';
      const normalizedCopies = Math.max(
        1,
        Math.min(999, Math.trunc(Number(initialProfileDraft.copies) || 1))
      );
      applyDraft({
        name: suggestedName,
        paperSize: initialProfileDraft.paperSize,
        paperSource: initialProfileDraft.paperSource,
        copiesText: String(normalizedCopies),
        colorMode: initialProfileDraft.colorMode,
        duplexMode: initialProfileDraft.duplexMode,
        scalingMode: initialProfileDraft.scalingMode,
      });
      onConsumeInitialProfileDraft?.();
      void focusAndScrollForm(Boolean(suggestedName));
    }
  });

  $effect(() => {
    if (!registerTabGuard) {
      return;
    }
    return registerTabGuard({
      handleEscape,
      hasUnsavedChanges: () => formMode !== null && isDirty,
      discardUnsavedChanges: forceDiscardForm,
    });
  });

  onDestroy(() => {
    if (statusTimer) {
      clearTimeout(statusTimer);
    }
    if (highlightTimer) {
      clearTimeout(highlightTimer);
    }
  });

  function announceStatus(message: string, profileId?: string) {
    statusMessage = message;
    if (statusTimer) {
      clearTimeout(statusTimer);
    }
    statusTimer = setTimeout(() => {
      statusMessage = null;
      statusTimer = null;
    }, 4500);

    if (highlightTimer) {
      clearTimeout(highlightTimer);
      highlightTimer = null;
    }
    if (profileId) {
      highlightedProfileId = profileId;
      highlightTimer = setTimeout(() => {
        highlightedProfileId = null;
        highlightTimer = null;
      }, 2400);
    }
  }

  function applyDraft(draft: ProfileDraft) {
    name = draft.name;
    paperSize = draft.paperSize;
    paperSource = draft.paperSource;
    copiesText = draft.copiesText;
    colorMode = draft.colorMode;
    duplexMode = draft.duplexMode;
    scalingMode = draft.scalingMode;
    baselineDraft = { ...draft };
    nameError = null;
    copiesError = null;
    formError = null;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
  }

  function captureActiveElement(): HTMLElement | null {
    return document.activeElement instanceof HTMLElement ? document.activeElement : null;
  }

  async function focusAndScrollForm(selectName = false) {
    await tick();
    formEl?.scrollIntoView?.({ block: 'nearest' });
    nameInputEl?.focus();
    if (selectName) {
      nameInputEl?.select();
    }
  }

  function openCreateForm() {
    lastFormTriggerEl = captureActiveElement();
    deletingProfileId = null;
    deleteError = null;
    formMode = 'create';
    editingId = null;
    applyDraft(EMPTY_DRAFT);
    void focusAndScrollForm(false);
  }

  function openTemplateForm(template: StarterTemplate) {
    lastFormTriggerEl = captureActiveElement();
    deletingProfileId = null;
    deleteError = null;
    formMode = 'create';
    editingId = null;
    applyDraft({
      name: buildUniqueName(template.name),
      paperSize: template.paperSize,
      paperSource: template.paperSource,
      copiesText: String(template.copies),
      colorMode: template.colorMode,
      duplexMode: template.duplexMode,
      scalingMode: template.scalingMode,
    });
    void focusAndScrollForm(true);
  }

  function buildUniqueName(baseName: string): string {
    const existing = new Set(vaultStore.printProfiles.map((p) => p.name.trim().toLowerCase()));
    if (!existing.has(baseName.trim().toLowerCase())) {
      return baseName;
    }
    let suffix = 2;
    while (existing.has(`${baseName} ${suffix}`.toLowerCase())) {
      suffix += 1;
    }
    return `${baseName} ${suffix}`;
  }

  function buildDuplicateName(sourceName: string): string {
    const base = `${sourceName.trim()} (Copy)`;
    const existing = new Set(vaultStore.printProfiles.map((p) => p.name.trim().toLowerCase()));
    if (!existing.has(base.toLowerCase())) {
      return base;
    }
    let suffix = 2;
    while (existing.has(`${sourceName.trim()} (Copy ${suffix})`.toLowerCase())) {
      suffix += 1;
    }
    return `${sourceName.trim()} (Copy ${suffix})`;
  }

  function applyDuplicateForm(profile: PrintProfile) {
    deletingProfileId = null;
    deleteError = null;
    formMode = 'create';
    editingId = null;
    applyDraft({
      name: buildDuplicateName(profile.name),
      paperSize: profile.paperSize,
      paperSource: profile.paperSource,
      copiesText: String(profile.copies),
      colorMode: profile.colorMode,
      duplexMode: profile.duplexMode,
      scalingMode: profile.scalingMode,
    });
    void focusAndScrollForm(true);
  }

  async function openDuplicateForm(profile: PrintProfile) {
    lastFormTriggerEl = captureActiveElement();
    if (formMode !== null && isDirty) {
      confirmDiscardOpen = true;
      pendingActionAfterDiscard = { type: 'duplicate', profile };
      await tick();
      formEl?.scrollIntoView?.({ block: 'nearest' });
      discardConfirmRef?.focusCancel();
      return;
    }
    applyDuplicateForm(profile);
  }

  function applyEditForm(profile: PrintProfile) {
    deletingProfileId = null;
    deleteError = null;
    formMode = 'edit';
    editingId = profile.id;
    applyDraft({
      name: profile.name,
      paperSize: profile.paperSize,
      paperSource: profile.paperSource,
      copiesText: String(profile.copies),
      colorMode: profile.colorMode,
      duplexMode: profile.duplexMode,
      scalingMode: profile.scalingMode,
    });
    void focusAndScrollForm(false);
  }

  async function openEditForm(profile: PrintProfile) {
    lastFormTriggerEl = captureActiveElement();
    if (formMode !== null && isDirty) {
      confirmDiscardOpen = true;
      pendingActionAfterDiscard = { type: 'edit', profile };
      await tick();
      formEl?.scrollIntoView?.({ block: 'nearest' });
      discardConfirmRef?.focusCancel();
      return;
    }
    applyEditForm(profile);
  }

  function forceDiscardForm() {
    formMode = null;
    editingId = null;
    nameError = null;
    copiesError = null;
    formError = null;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
  }

  async function closeForm(restoreFocus = true) {
    forceDiscardForm();
    if (!restoreFocus) {
      return;
    }
    await tick();
    if (lastFormTriggerEl?.isConnected) {
      lastFormTriggerEl.focus();
    } else if (headerNewBtnEl?.isConnected) {
      headerNewBtnEl.focus();
    } else if (emptyNewBtnEl?.isConnected) {
      emptyNewBtnEl.focus();
    }
  }

  async function requestCancelForm() {
    if (isDirty) {
      confirmDiscardOpen = true;
      pendingActionAfterDiscard = { type: 'close' };
      await tick();
      discardConfirmRef?.focusCancel();
      return;
    }
    await closeForm(true);
  }

  async function confirmDiscardFormChanges() {
    const action = pendingActionAfterDiscard;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    if (action?.type === 'delete') {
      forceDiscardForm();
      await openDeleteConfirm(action.profileId);
      return;
    }
    if (action?.type === 'edit') {
      const fresh =
        vaultStore.printProfiles.find((p) => p.id === action.profile.id) ?? action.profile;
      applyEditForm(fresh);
      return;
    }
    if (action?.type === 'duplicate') {
      const fresh =
        vaultStore.printProfiles.find((p) => p.id === action.profile.id) ?? action.profile;
      applyDuplicateForm(fresh);
      return;
    }
    await closeForm(true);
  }

  function cancelDiscardPrompt() {
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    nameInputEl?.focus();
  }

  async function openDeleteConfirm(profileId: string) {
    deletingProfileId = profileId;
    deleteError = null;
    await tick();
    deleteConfirmRef?.scrollIntoView();
    deleteConfirmRef?.focusCancel();
  }

  async function requestDelete(profile: PrintProfile) {
    lastDeleteTriggerEl = captureActiveElement();
    if (formMode !== null) {
      if (isDirty) {
        confirmDiscardOpen = true;
        pendingActionAfterDiscard = { type: 'delete', profileId: profile.id };
        await tick();
        formEl?.scrollIntoView?.({ block: 'nearest' });
        discardConfirmRef?.focusCancel();
        return;
      }
      forceDiscardForm();
    }
    await openDeleteConfirm(profile.id);
  }

  async function cancelDelete(restoreFocus = true) {
    deletingProfileId = null;
    deleteError = null;
    if (!restoreFocus) {
      return;
    }
    await tick();
    if (lastDeleteTriggerEl?.isConnected) {
      lastDeleteTriggerEl.focus();
    }
  }

  function handleEscape(): boolean {
    if (deletingProfileId !== null) {
      if (!isDeleting) {
        void cancelDelete(true);
      }
      return true;
    }
    if (formMode !== null) {
      if (isSubmitting) {
        return true;
      }
      if (confirmDiscardOpen) {
        cancelDiscardPrompt();
        return true;
      }
      void requestCancelForm();
      return true;
    }
    return false;
  }

  function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) {
      return false;
    }
    const tag = target.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (
      (event.metaKey || event.ctrlKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === 'n'
    ) {
      if (formMode !== null || deletingProfileId !== null || isEditableTarget(event.target)) {
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      openCreateForm();
    }
  }

  function validateForm(): { trimmedName: string; parsedCopies: number } | null {
    const trimmedName = name.trim();

    let nextNameError: string | null = null;
    if (!trimmedName) {
      nextNameError = 'Enter a Print Profile name.';
    } else {
      const duplicate = vaultStore.printProfiles.find(
        (p) => p.id !== editingId && p.name.trim().toLowerCase() === trimmedName.toLowerCase()
      );
      if (duplicate) {
        nextNameError = `A Print Profile named “${duplicate.name}” already exists.`;
      }
    }

    const copiesValidation = validateCopies(copiesText);
    const nextCopiesError = copiesValidation.error;

    nameError = nextNameError;
    copiesError = nextCopiesError;

    if (nextNameError) {
      nameInputEl?.focus();
      return null;
    }
    if (nextCopiesError) {
      copiesInputEl?.focus();
      return null;
    }
    return { trimmedName, parsedCopies: copiesValidation.copies };
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const validated = validateForm();
    if (!validated) {
      return;
    }

    formError = null;
    confirmDiscardOpen = false;
    pendingActionAfterDiscard = null;
    isSubmitting = true;
    try {
      if (formMode === 'edit' && editingId) {
        const updated = await vaultStore.updatePrintProfile({
          id: editingId,
          name: validated.trimmedName,
          paperSize,
          paperSource,
          copies: validated.parsedCopies,
          colorMode,
          duplexMode,
          scalingMode,
        });
        if (updated) {
          announceStatus(`Updated “${updated.name}”`, updated.id);
          await closeForm(true);
        } else {
          formError = vaultStore.errorMessage ?? 'Could not save Print Profile. Try again.';
        }
      } else {
        const created = await vaultStore.createPrintProfile({
          name: validated.trimmedName,
          paperSize,
          paperSource,
          copies: validated.parsedCopies,
          colorMode,
          duplexMode,
          scalingMode,
        });
        if (created) {
          announceStatus(`Created “${created.name}”`, created.id);
          await closeForm(true);
        } else {
          formError = vaultStore.errorMessage ?? 'Could not create Print Profile. Try again.';
        }
      }
    } finally {
      isSubmitting = false;
    }
  }

  async function handleConfirmDelete() {
    const target = deletingProfile;
    if (!target) {
      return;
    }
    deleteError = null;
    isDeleting = true;
    try {
      const ok = await vaultStore.deletePrintProfile(target.id);
      if (ok) {
        if (editingId === target.id) {
          forceDiscardForm();
        }
        deletingProfileId = null;
        deleteError = null;
        announceStatus(`Deleted “${target.name}”`);
        await tick();
        if (headerNewBtnEl?.isConnected) {
          headerNewBtnEl.focus();
        } else if (emptyNewBtnEl?.isConnected) {
          emptyNewBtnEl.focus();
        }
      } else {
        deleteError =
          vaultStore.errorMessage ?? `Could not delete “${target.name}”. Try again.`;
      }
    } finally {
      isDeleting = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-5" data-testid="print-profiles-settings">
  <div class="flex items-start justify-between gap-4">
    <div class="min-w-0">
      <h3 class="text-sm font-semibold text-slate-900">Vault Print Profiles</h3>
      <p class="mt-1 text-xs leading-relaxed text-slate-500">
        Reusable printing options stored in your Vault. Editing a Print Profile updates every
        linked Asset that hasn&rsquo;t overridden that field.
      </p>
    </div>
    {#if formMode === null && vaultStore.printProfiles.length > 0}
      <button
        bind:this={headerNewBtnEl}
        type="button"
        title="New Print Profile (⌘N)"
        onclick={openCreateForm}
        class="lv-press inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>New Print Profile</span>
      </button>
    {/if}
  </div>

  {#if statusMessage}
    <div
      role="status"
      aria-live="polite"
      data-testid="print-profile-status"
      class="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-900"
    >
      <CheckCircle2 class="h-4 w-4 shrink-0 text-emerald-600" />
      <span>{statusMessage}</span>
    </div>
  {/if}

  {#if formMode !== null}
    <form
      bind:this={formEl}
      novalidate
      onsubmit={handleSubmit}
      data-testid="print-profile-form"
      class="space-y-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4"
    >
      <div>
        <h4 class="break-words text-sm font-semibold text-slate-900">
          {#if formMode === 'edit' && editingProfile}
            Edit &ldquo;{editingProfile.name}&rdquo;
          {:else}
            New Print Profile
          {/if}
        </h4>
      </div>

      {#if formMode === 'edit' && editingProfile && editingProfile.linkedAssetCount > 0}
        <div
          data-testid="print-profile-live-impact"
          class="flex items-start gap-2 rounded-lg border border-sky-200 bg-sky-50/90 px-3 py-2 text-xs text-sky-900"
        >
          <Info class="mt-0.5 h-3.5 w-3.5 shrink-0 text-sky-600" />
          <p>
            Changes apply live to
            <strong class="font-semibold tabular-nums">
              {editingProfile.linkedAssetCount} linked
              {editingProfile.linkedAssetCount === 1 ? 'Asset' : 'Assets'}
            </strong>
            unless overridden per Asset.
          </p>
        </div>
      {/if}

      {#if formError}
        <div
          role="alert"
          class="flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-800"
        >
          <AlertTriangle class="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600" />
          <span>{formError}</span>
        </div>
      {/if}

      <!-- Print Profile Name -->
      <div>
        <label for="print-profile-name" class="block text-xs font-medium text-slate-700">
          Print Profile Name
        </label>
        <input
          bind:this={nameInputEl}
          id="print-profile-name"
          type="text"
          bind:value={name}
          oninput={() => {
            if (nameError) {
              nameError = null;
            }
            if (formError) {
              formError = null;
            }
          }}
          aria-invalid={nameError ? 'true' : undefined}
          aria-describedby={nameError ? 'print-profile-name-error' : undefined}
          placeholder="e.g. Class Worksheet, A3 Poster"
          class="mt-1 w-full rounded-lg border bg-white px-3 py-2 text-sm text-slate-900 shadow-2xs transition focus-visible:outline-none focus-visible:ring-2 {nameError
            ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
            : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
        />
        {#if nameError}
          <p id="print-profile-name-error" role="alert" class="mt-1 text-xs text-rose-700">
            {nameError}
          </p>
        {/if}
      </div>

      <!-- Primary print settings -->
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-12">
        <div class="sm:col-span-2">
          <label for="print-profile-paper-size" class="block text-xs font-medium text-slate-700">
            Paper Size
          </label>
          <select
            id="print-profile-paper-size"
            bind:value={paperSize}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
          >
            {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

        <div class="sm:col-span-2">
          <label for="print-profile-copies" class="block text-xs font-medium text-slate-700">
            Copies
          </label>
          <input
            bind:this={copiesInputEl}
            id="print-profile-copies"
            type="number"
            min="1"
            max="999"
            step="1"
            value={copiesText}
            oninput={(e) => {
              copiesText = e.currentTarget.value;
              if (copiesError) {
                copiesError = null;
              }
              if (formError) {
                formError = null;
              }
            }}
            aria-invalid={copiesError ? 'true' : undefined}
            aria-describedby={copiesError ? 'print-profile-copies-error' : undefined}
            class="mt-1 w-full rounded-lg border bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 transition focus-visible:outline-none focus-visible:ring-2 {copiesError
              ? 'border-rose-400 focus-visible:border-rose-500 focus-visible:ring-rose-500/20'
              : 'border-slate-200 focus-visible:border-slate-500 focus-visible:ring-slate-900/20'}"
          />
        </div>

        <div class="col-span-2 sm:col-span-4">
          <span id="print-profile-color-label" class="block text-xs font-medium text-slate-700">
            Color
          </span>
          <div
            role="radiogroup"
            aria-labelledby="print-profile-color-label"
            class="mt-1 grid grid-cols-2 gap-0.5 rounded-lg border border-slate-200 bg-slate-100/80 p-0.5"
          >
            {#each COLOR_MODE_OPTIONS as opt (opt.value)}
              <label
                class="relative flex cursor-pointer items-center justify-center rounded-md px-2 py-1 text-xs font-medium transition has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-slate-900 has-[:focus-visible]:ring-offset-1 {colorMode ===
                opt.value
                  ? 'bg-white text-slate-900 shadow-2xs ring-1 ring-slate-200/80'
                  : 'text-slate-600 hover:text-slate-900'}"
              >
                <input
                  type="radio"
                  name="print-profile-color-mode"
                  value={opt.value}
                  checked={colorMode === opt.value}
                  onchange={() => {
                    colorMode = opt.value;
                  }}
                  class="sr-only"
                />
                <span>{opt.label}</span>
              </label>
            {/each}
          </div>
        </div>

        <div class="col-span-2 sm:col-span-4">
          <label for="print-profile-duplex-mode" class="block text-xs font-medium text-slate-700">
            Sides
          </label>
          <select
            id="print-profile-duplex-mode"
            bind:value={duplexMode}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
          >
            {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>
      </div>

      {#if copiesError}
        <p id="print-profile-copies-error" role="alert" class="-mt-2 text-xs text-rose-700">
          {copiesError}
        </p>
      {/if}

      <!-- Secondary paper handling settings -->
      <div class="grid grid-cols-1 gap-3 border-t border-slate-200/70 pt-3 sm:grid-cols-2">
        <div>
          <label for="print-profile-paper-source" class="block text-xs font-medium text-slate-700">
            Paper Tray
          </label>
          <select
            id="print-profile-paper-source"
            bind:value={paperSource}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
          >
            {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="print-profile-scaling-mode" class="block text-xs font-medium text-slate-700">
            Scaling
          </label>
          <select
            id="print-profile-scaling-mode"
            bind:value={scalingMode}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 transition focus-visible:border-slate-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900/20"
          >
            {#each SCALING_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>
      </div>

      <!-- Live summary preview -->
      <div
        data-testid="print-profile-live-preview"
        class="flex flex-wrap items-center gap-x-2 gap-y-1 rounded-lg border border-slate-200/80 bg-white px-3 py-2 text-xs text-slate-600"
      >
        <span class="font-medium text-slate-500">Summary</span>
        <span class="tabular-nums text-slate-800">{livePreviewSummary}</span>
      </div>

      {#if confirmDiscardOpen}
        <InlineConfirmBanner
          bind:this={discardConfirmRef}
          tone="warning"
          ariaLabel="Discard unsaved Print Profile changes"
          testId="print-profile-discard-confirm"
          cancelLabel="Keep editing"
          confirmLabel="Discard changes"
          onCancel={cancelDiscardPrompt}
          onConfirm={() => void confirmDiscardFormChanges()}
        >
          Discard unsaved changes to this Print Profile?
        </InlineConfirmBanner>
      {:else}
        <div class="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            disabled={isSubmitting}
            onclick={() => void requestCancelForm()}
            class="lv-press rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={isSubmitting}
            class="lv-press rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
          >
            {#if isSubmitting}
              {formMode === 'edit' ? 'Saving…' : 'Creating…'}
            {:else}
              {formMode === 'edit' ? 'Save Print Profile' : 'Create Print Profile'}
            {/if}
          </button>
        </div>
      {/if}
    </form>
  {/if}

  {#if vaultStore.printProfiles.length === 0 && formMode === null}
    <div
      data-testid="print-profiles-empty-state"
      class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-6 py-8 text-center"
    >
      <Printer class="h-7 w-7 text-slate-400" />
      <p class="mt-2.5 text-sm font-semibold text-slate-800">No Print Profiles yet</p>
      <p class="mt-1 max-w-md text-xs leading-relaxed text-slate-500">
        Create a Print Profile to reuse paper size, copies, color, and sides across linked Assets.
      </p>

      <button
        bind:this={emptyNewBtnEl}
        type="button"
        title="New Print Profile (⌘N)"
        onclick={openCreateForm}
        class="lv-press mt-4 inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>New Print Profile</span>
      </button>

      <div class="mt-5 w-full max-w-lg border-t border-slate-200/80 pt-4">
        <p class="text-xs font-medium text-slate-600">Or start from a common setup:</p>
        <div class="mt-2.5 grid grid-cols-1 gap-2 sm:grid-cols-3">
          {#each STARTER_TEMPLATES as template (template.id)}
            <button
              type="button"
              data-testid="starter-template-{template.id}"
              onclick={() => openTemplateForm(template)}
              class="lv-press flex flex-col items-start rounded-lg border border-slate-200 bg-white px-3 py-2 text-left transition hover:border-slate-300 hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
            >
              <span class="text-xs font-semibold text-slate-800">{template.name}</span>
              <span class="mt-0.5 text-[11px] leading-snug tabular-nums text-slate-500">
                {template.description}
              </span>
            </button>
          {/each}
        </div>
      </div>
    </div>
  {:else if vaultStore.printProfiles.length > 0}
    <ul class="divide-y divide-slate-100 overflow-hidden rounded-xl border border-slate-200 bg-white">
      {#each vaultStore.printProfiles as profile (profile.id)}
        {@const isEditingRow = formMode === 'edit' && editingId === profile.id}
        {@const isDeletingRow = deletingProfile?.id === profile.id}
        {@const isHighlightedRow = highlightedProfileId === profile.id}
        <li
          data-testid="print-profile-row"
          data-editing={isEditingRow ? 'true' : undefined}
          class="transition-colors duration-300 {isEditingRow
            ? 'bg-slate-50 ring-1 ring-inset ring-slate-300'
            : isHighlightedRow
              ? 'bg-emerald-50/60'
              : 'bg-white'}"
        >
          <div class="flex items-start justify-between gap-3 px-4 py-3">
            <div class="min-w-0 flex-1">
              <div class="flex min-w-0 items-center gap-2">
                <span
                  class="min-w-0 truncate text-sm font-semibold text-slate-900"
                  title={profile.name}
                >
                  {profile.name}
                </span>
                {#if isEditingRow}
                  <span
                    class="shrink-0 rounded-full bg-slate-900 px-2 py-0.5 text-xs font-medium text-white"
                  >
                    Editing
                  </span>
                {/if}
                <span
                  data-testid="print-profile-linked-count"
                  class="shrink-0 rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium tabular-nums text-slate-600"
                >
                  {profile.linkedAssetCount}
                  {profile.linkedAssetCount === 1 ? 'Asset' : 'Assets'}
                </span>
              </div>

              <!-- Structured scannable metadata tokens -->
              <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs">
                <span
                  class="inline-flex items-center rounded-md px-1.5 py-0.5 font-medium {profile.paperSize ===
                  'a3'
                    ? 'bg-amber-50 text-amber-900 ring-1 ring-amber-200/80'
                    : 'bg-slate-100 text-slate-700'}"
                >
                  {formatPaperSize(profile.paperSize)}
                </span>
                <span
                  class="inline-flex items-center rounded-md bg-slate-100 px-1.5 py-0.5 font-medium tabular-nums text-slate-700"
                >
                  {formatCopies(profile.copies)}
                </span>
                <span
                  class="inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 font-medium {profile.colorMode ===
                  'color'
                    ? 'bg-sky-50 text-sky-900 ring-1 ring-sky-200/80'
                    : 'bg-slate-100 text-slate-700'}"
                >
                  <span
                    class="h-1.5 w-1.5 rounded-full {profile.colorMode === 'color'
                      ? 'bg-sky-500'
                      : 'bg-slate-500'}"
                    aria-hidden="true"
                  ></span>
                  <span>{formatColorMode(profile.colorMode)}</span>
                </span>
                <span
                  class="inline-flex items-center rounded-md bg-slate-100 px-1.5 py-0.5 text-slate-700"
                >
                  {formatDuplexMode(profile.duplexMode)}
                </span>
                {#if profile.paperSource === 'bypassTray'}
                  <span
                    class="inline-flex items-center rounded-md bg-amber-50 px-1.5 py-0.5 font-medium text-amber-900 ring-1 ring-amber-200/80"
                  >
                    {formatPaperSource(profile.paperSource)}
                  </span>
                {:else}
                  <span class="px-1 py-0.5 text-slate-500">
                    {formatPaperSource(profile.paperSource)}
                  </span>
                {/if}
                {#if profile.scalingMode === 'fitToPage'}
                  <span
                    class="inline-flex items-center rounded-md bg-amber-50 px-1.5 py-0.5 font-medium text-amber-900 ring-1 ring-amber-200/80"
                  >
                    {formatScalingMode(profile.scalingMode)}
                  </span>
                {:else}
                  <span class="px-1 py-0.5 text-slate-500">
                    {formatScalingMode(profile.scalingMode)}
                  </span>
                {/if}
              </div>
            </div>

            <div class="flex shrink-0 items-center gap-0.5">
              <button
                type="button"
                aria-label="Duplicate Print Profile {profile.name}"
                title="Duplicate Print Profile"
                onclick={() => void openDuplicateForm(profile)}
                class="inline-flex h-8 w-8 items-center justify-center rounded-lg text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
              >
                <Copy class="h-4 w-4" />
              </button>
              <button
                type="button"
                aria-label="Edit Print Profile {profile.name}"
                title="Edit Print Profile"
                onclick={() => void openEditForm(profile)}
                class="inline-flex h-8 w-8 items-center justify-center rounded-lg text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
              >
                <Pencil class="h-4 w-4" />
              </button>
              <span class="mx-1 h-4 w-px bg-slate-200" aria-hidden="true"></span>
              <button
                type="button"
                aria-label="Delete Print Profile {profile.name}"
                title="Delete Print Profile"
                onclick={() => void requestDelete(profile)}
                class="inline-flex h-8 w-8 items-center justify-center rounded-lg text-slate-500 transition hover:bg-rose-50 hover:text-rose-600 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1"
              >
                <Trash2 class="h-4 w-4" />
              </button>
            </div>
          </div>

          {#if isDeletingRow && deletingProfile}
            <InlineConfirmBanner
              bind:this={deleteConfirmRef}
              tone="danger"
              ariaLabel="Confirm delete Print Profile"
              testId="delete-print-profile-confirm"
              title={`Delete \u201C${deletingProfile.name}\u201D?`}
              confirmLabel="Delete Print Profile"
              busyLabel="Deleting…"
              isBusy={isDeleting}
              error={deleteError}
              errorTestId="delete-print-profile-error"
              onDismissError={() => (deleteError = null)}
              onCancel={() => void cancelDelete(true)}
              onConfirm={() => void handleConfirmDelete()}
              class="mx-4 mb-3"
            >
              {#if deletingProfile.linkedAssetCount > 0}
                This Print Profile is linked to
                <strong class="font-semibold tabular-nums">
                  {deletingProfile.linkedAssetCount}
                  {deletingProfile.linkedAssetCount === 1 ? 'Asset' : 'Assets'}
                </strong>. Deleting it will detach those Assets cleanly while preserving any
                explicit per-Asset overrides.
              {:else}
                No Assets are currently linked to this Print Profile.
              {/if}
            </InlineConfirmBanner>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>
