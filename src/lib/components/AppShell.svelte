<script lang="ts">
  import {
    BookOpen,
    ChevronDown,
    FolderOpen,
    FolderPlus,
    Inbox,
    Layers,
  } from 'lucide-svelte';
  import type { NavSelection, VaultInfo } from '$lib/types';

  interface Props {
    vault: VaultInfo;
    navSelection: NavSelection;
    errorMessage: string | null;
    isBusy: boolean;
    onSelectNav: (selection: NavSelection) => void;
    onOpenVault: () => Promise<boolean>;
    onCreateVault: () => Promise<boolean>;
    onDismissError: () => void;
  }

  let {
    vault,
    navSelection,
    errorMessage,
    isBusy,
    onSelectNav,
    onOpenVault,
    onCreateVault,
    onDismissError,
  }: Props = $props();

  let switcherOpen = $state(false);

  const sectionHeading = $derived(
    navSelection.kind === 'all'
      ? 'All Lessons'
      : navSelection.kind === 'unassigned'
        ? 'Unassigned'
        : 'Theme'
  );

  async function handleOpenVault() {
    switcherOpen = false;
    await onOpenVault();
  }

  async function handleCreateVault() {
    switcherOpen = false;
    await onCreateVault();
  }
</script>

<div class="flex h-full min-h-screen w-full overflow-hidden bg-[#f5f6f8] text-slate-900">
  <!-- Dark charcoal macOS sidebar -->
  <aside class="flex w-64 shrink-0 flex-col bg-[#1e232a] text-slate-200 select-none">
    <!-- Vault switcher header -->
    <div class="relative border-b border-white/10 p-3">
      <button
        type="button"
        aria-label="Switch Vault"
        aria-haspopup="menu"
        aria-expanded={switcherOpen}
        disabled={isBusy}
        onclick={() => (switcherOpen = !switcherOpen)}
        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition hover:bg-white/10 disabled:opacity-60"
      >
        <div class="flex min-w-0 items-center gap-2.5">
          <div
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-emerald-500/20 text-emerald-400"
          >
            <BookOpen class="h-4 w-4" />
          </div>
          <div class="min-w-0">
            <div class="truncate text-sm font-semibold text-white">{vault.name}</div>
            <div class="truncate text-[11px] text-slate-400">Vault</div>
          </div>
        </div>
        <ChevronDown class="h-4 w-4 shrink-0 text-slate-400" />
      </button>

      {#if switcherOpen}
        <div
          role="menu"
          class="absolute left-3 right-3 top-full z-20 mt-1.5 rounded-xl border border-white/10 bg-[#252b34] p-1.5 shadow-xl"
        >
          <div class="border-b border-white/10 px-2.5 py-1.5">
            <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-400">
              Current Vault
            </div>
            <div class="mt-0.5 truncate font-mono text-[11px] text-slate-300" title={vault.path}>
              {vault.path}
            </div>
          </div>
          <div class="mt-1 space-y-0.5">
            <button
              type="button"
              role="menuitem"
              onclick={handleOpenVault}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-200 transition hover:bg-white/10 hover:text-white"
            >
              <FolderOpen class="h-3.5 w-3.5 text-slate-400" />
              Open Existing Vault…
            </button>
            <button
              type="button"
              role="menuitem"
              onclick={handleCreateVault}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-left text-xs font-medium text-slate-200 transition hover:bg-white/10 hover:text-white"
            >
              <FolderPlus class="h-3.5 w-3.5 text-slate-400" />
              Create New Vault…
            </button>
          </div>
        </div>
      {/if}
    </div>

    <!-- Primary navigation -->
    <nav aria-label="Vault navigation" class="flex-1 overflow-y-auto px-2.5 py-3">
      <div class="space-y-0.5">
        <button
          type="button"
          onclick={() => onSelectNav({ kind: 'all' })}
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium transition {navSelection.kind ===
          'all'
            ? 'bg-white/10 text-white'
            : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
        >
          <Layers class="h-4 w-4 text-slate-400" />
          <span>All Lessons</span>
        </button>

        <button
          type="button"
          onclick={() => onSelectNav({ kind: 'unassigned' })}
          class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium transition {navSelection.kind ===
          'unassigned'
            ? 'bg-white/10 text-white'
            : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
        >
          <Inbox class="h-4 w-4 text-slate-400" />
          <span>Unassigned</span>
        </button>
      </div>

      <!-- Themes section placeholder for Ticket 02 -->
      <div class="mt-6">
        <div class="px-2.5 text-[11px] font-semibold uppercase tracking-wider text-slate-400">
          Themes
        </div>
        <p class="mt-2 px-2.5 text-xs text-slate-500">No Themes yet</p>
      </div>
    </nav>
  </aside>

  <!-- Main light content area -->
  <div class="flex min-w-0 flex-1 flex-col">
    <!-- Top bar -->
    <header class="flex h-14 shrink-0 items-center justify-between border-b border-slate-200 bg-white px-6">
      <h1 class="text-base font-semibold tracking-tight text-slate-900">{sectionHeading}</h1>
      <div class="text-xs text-slate-400">
        {vault.lessonCount} {vault.lessonCount === 1 ? 'Lesson' : 'Lessons'}
      </div>
    </header>

    {#if errorMessage}
      <div
        role="alert"
        class="mx-6 mt-4 flex items-center justify-between gap-3 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
      >
        <span>{errorMessage}</span>
        <button
          type="button"
          onclick={onDismissError}
          class="text-xs font-medium text-rose-700 hover:text-rose-900"
        >
          Dismiss
        </button>
      </div>
    {/if}

    <!-- Clean empty state canvas -->
    <main class="flex flex-1 flex-col items-center justify-center p-8">
      <div class="max-w-md text-center">
        <div
          class="mx-auto mb-4 flex h-14 w-14 items-center justify-center rounded-2xl bg-white text-slate-400 shadow-sm ring-1 ring-slate-200"
        >
          <BookOpen class="h-7 w-7" />
        </div>
        <h2 class="text-lg font-semibold text-slate-900">Your Vault is empty</h2>
        <p class="mt-1.5 text-sm text-slate-500">
          This Vault is stored locally in <span class="font-medium text-slate-700">{vault.name}</span>.
          Create your first Theme and Lesson to start organizing teaching notes, Props, and Assets.
        </p>
      </div>
    </main>
  </div>
</div>
