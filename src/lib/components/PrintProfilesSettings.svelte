<script lang="ts">
  import { Pencil, Plus, Printer, Trash2 } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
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
    formatPrintProfileSummary,
    PAPER_SIZE_OPTIONS,
    PAPER_SOURCE_OPTIONS,
    SCALING_MODE_OPTIONS,
  } from '$lib/utils/printSettingsFormat';

  const vaultStore = useVaultStore();

  type FormMode = 'create' | 'edit' | null;

  let formMode = $state<FormMode>(null);
  let editingId = $state<string | null>(null);
  let name = $state('');
  let paperSize = $state<PaperSize>('a4');
  let paperSource = $state<PaperSource>('auto');
  let copies = $state(1);
  let colorMode = $state<ColorMode>('grayscale');
  let duplexMode = $state<DuplexMode>('oneSided');
  let scalingMode = $state<ScalingMode>('actualSize');
  let formError = $state<string | null>(null);
  let isSubmitting = $state(false);
  let deletingProfile = $state<PrintProfile | null>(null);
  let isDeleting = $state(false);

  function openCreateForm() {
    formMode = 'create';
    editingId = null;
    name = '';
    paperSize = 'a4';
    paperSource = 'auto';
    copies = 1;
    colorMode = 'grayscale';
    duplexMode = 'oneSided';
    scalingMode = 'actualSize';
    formError = null;
    deletingProfile = null;
  }

  function openEditForm(profile: PrintProfile) {
    formMode = 'edit';
    editingId = profile.id;
    name = profile.name;
    paperSize = profile.paperSize;
    paperSource = profile.paperSource;
    copies = profile.copies;
    colorMode = profile.colorMode;
    duplexMode = profile.duplexMode;
    scalingMode = profile.scalingMode;
    formError = null;
    deletingProfile = null;
  }

  function closeForm() {
    formMode = null;
    editingId = null;
    formError = null;
  }

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      formError = 'Print Profile name is required.';
      return;
    }
    const parsedCopies = Math.trunc(Number(copies));
    if (!Number.isFinite(parsedCopies) || parsedCopies < 1 || parsedCopies > 999) {
      formError = 'Copies must be between 1 and 999.';
      return;
    }

    formError = null;
    isSubmitting = true;
    try {
      if (formMode === 'edit' && editingId) {
        const updated = await vaultStore.updatePrintProfile({
          id: editingId,
          name: trimmed,
          paperSize,
          paperSource,
          copies: parsedCopies,
          colorMode,
          duplexMode,
          scalingMode,
        });
        if (updated) {
          closeForm();
        } else {
          formError = vaultStore.errorMessage ?? 'Failed to update Print Profile.';
        }
      } else {
        const created = await vaultStore.createPrintProfile({
          name: trimmed,
          paperSize,
          paperSource,
          copies: parsedCopies,
          colorMode,
          duplexMode,
          scalingMode,
        });
        if (created) {
          closeForm();
        } else {
          formError = vaultStore.errorMessage ?? 'Failed to create Print Profile.';
        }
      }
    } finally {
      isSubmitting = false;
    }
  }

  async function handleConfirmDelete() {
    if (!deletingProfile) {
      return;
    }
    isDeleting = true;
    try {
      const ok = await vaultStore.deletePrintProfile(deletingProfile.id);
      if (ok) {
        if (editingId === deletingProfile.id) {
          closeForm();
        }
        deletingProfile = null;
      }
    } finally {
      isDeleting = false;
    }
  }
</script>

<div class="space-y-5" data-testid="print-profiles-settings">
  <div class="flex items-start justify-between gap-4">
    <div>
      <h3 class="text-sm font-semibold text-slate-900">Vault Print Profiles</h3>
      <p class="mt-1 text-xs text-slate-500">
        Reusable print recipes stored in your Vault. Editing a Print Profile updates every linked
        Asset that hasn&rsquo;t overridden that field.
      </p>
    </div>
    {#if formMode === null}
      <button
        type="button"
        onclick={openCreateForm}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800"
      >
        <Plus class="h-3.5 w-3.5" />
        <span>New Print Profile</span>
      </button>
    {/if}
  </div>

  {#if formMode !== null}
    <form
      onsubmit={handleSubmit}
      data-testid="print-profile-form"
      class="space-y-4 rounded-xl border border-slate-200 bg-slate-50/70 p-4"
    >
      <div class="flex items-center justify-between">
        <h4 class="text-xs font-semibold uppercase tracking-wider text-slate-600">
          {formMode === 'edit' ? 'Edit Print Profile' : 'New Print Profile'}
        </h4>
        <button
          type="button"
          onclick={closeForm}
          class="text-xs font-medium text-slate-500 hover:text-slate-800"
        >
          Cancel
        </button>
      </div>

      {#if formError}
        <p role="alert" class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
          {formError}
        </p>
      {/if}

      <div>
        <label for="print-profile-name" class="block text-xs font-medium text-slate-700">
          Profile Name
        </label>
        <input
          id="print-profile-name"
          type="text"
          bind:value={name}
          placeholder="e.g. Class Worksheet, A3 Poster"
          class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 shadow-2xs focus:border-slate-400 focus:outline-none"
        />
      </div>

      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
        <div>
          <label for="print-profile-paper-size" class="block text-xs font-medium text-slate-700">
            Paper Size
          </label>
          <select
            id="print-profile-paper-size"
            bind:value={paperSize}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            {#each PAPER_SIZE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="print-profile-paper-source" class="block text-xs font-medium text-slate-700">
            Tray
          </label>
          <select
            id="print-profile-paper-source"
            bind:value={paperSource}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            {#each PAPER_SOURCE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="print-profile-copies" class="block text-xs font-medium text-slate-700">
            Copies
          </label>
          <input
            id="print-profile-copies"
            type="number"
            min="1"
            max="999"
            bind:value={copies}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs tabular-nums text-slate-900 focus:border-slate-400 focus:outline-none"
          />
        </div>

        <div>
          <label for="print-profile-color-mode" class="block text-xs font-medium text-slate-700">
            Color
          </label>
          <select
            id="print-profile-color-mode"
            bind:value={colorMode}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            {#each COLOR_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>

        <div>
          <label for="print-profile-duplex-mode" class="block text-xs font-medium text-slate-700">
            Duplex
          </label>
          <select
            id="print-profile-duplex-mode"
            bind:value={duplexMode}
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            {#each DUPLEX_MODE_OPTIONS as opt (opt.value)}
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
            class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900 focus:border-slate-400 focus:outline-none"
          >
            {#each SCALING_MODE_OPTIONS as opt (opt.value)}
              <option value={opt.value}>{opt.label}</option>
            {/each}
          </select>
        </div>
      </div>

      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={closeForm}
          class="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={isSubmitting}
          class="rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
        >
          {formMode === 'edit' ? 'Save Profile' : 'Create Profile'}
        </button>
      </div>
    </form>
  {/if}

  {#if deletingProfile}
    <div
      role="alertdialog"
      aria-label="Confirm delete Print Profile"
      data-testid="delete-print-profile-confirm"
      class="rounded-xl border border-rose-200 bg-rose-50/80 p-4"
    >
      <p class="text-xs font-semibold text-rose-900">
        Delete &ldquo;{deletingProfile.name}&rdquo;?
      </p>
      <p class="mt-1 text-xs text-rose-800">
        {#if deletingProfile.linkedAssetCount > 0}
          This Print Profile is linked to
          <strong class="font-semibold">
            {deletingProfile.linkedAssetCount}
            {deletingProfile.linkedAssetCount === 1 ? 'Asset' : 'Assets'}
          </strong>.
          Deleting it will detach those Assets cleanly while preserving any explicit per-Asset
          overrides.
        {:else}
          No Assets are currently linked to this Print Profile.
        {/if}
      </p>
      <div class="mt-3 flex items-center justify-end gap-2">
        <button
          type="button"
          onclick={() => (deletingProfile = null)}
          disabled={isDeleting}
          class="rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          Cancel
        </button>
        <button
          type="button"
          onclick={() => void handleConfirmDelete()}
          disabled={isDeleting}
          class="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-700 disabled:opacity-60"
        >
          Delete Print Profile
        </button>
      </div>
    </div>
  {/if}

  {#if vaultStore.printProfiles.length === 0}
    <div class="flex flex-col items-center justify-center rounded-xl border border-dashed border-slate-200 bg-slate-50/50 px-6 py-8 text-center">
      <Printer class="h-7 w-7 text-slate-300" />
      <p class="mt-2 text-sm font-medium text-slate-700">No Print Profiles yet</p>
      <p class="mt-1 text-xs text-slate-500">
        Create a Print Profile like &ldquo;Class Worksheet&rdquo; or &ldquo;A3 Poster&rdquo; to
        reuse print settings across Assets.
      </p>
    </div>
  {:else}
    <ul class="divide-y divide-slate-100 rounded-xl border border-slate-200 bg-white">
      {#each vaultStore.printProfiles as profile (profile.id)}
        <li
          data-testid="print-profile-row"
          class="flex items-center justify-between gap-3 px-4 py-3"
        >
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <span class="truncate text-sm font-semibold text-slate-900">{profile.name}</span>
              <span
                data-testid="print-profile-linked-count"
                class="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium tabular-nums text-slate-600"
              >
                {profile.linkedAssetCount}
                {profile.linkedAssetCount === 1 ? 'Asset' : 'Assets'}
              </span>
            </div>
            <p class="mt-0.5 text-xs text-slate-500">{formatPrintProfileSummary(profile)}</p>
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              aria-label="Edit Print Profile {profile.name}"
              onclick={() => openEditForm(profile)}
              class="rounded-lg p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900"
            >
              <Pencil class="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              aria-label="Delete Print Profile {profile.name}"
              onclick={() => {
                deletingProfile = profile;
              }}
              class="rounded-lg p-1.5 text-slate-500 transition hover:bg-rose-50 hover:text-rose-600"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>
