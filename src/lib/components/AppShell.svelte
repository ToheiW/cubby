<script lang="ts">
  import {
    BookOpen,
    ChevronDown,
    FolderOpen,
    FolderPlus,
    Inbox,
    Layers,
    Pencil,
    Plus,
    Trash2,
  } from 'lucide-svelte';
  import type {
    CreateThemeInput,
    NavSelection,
    Theme,
    UpdateThemeInput,
    VaultInfo,
  } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import DeleteThemeDialog from './DeleteThemeDialog.svelte';
  import ThemeIcon from './ThemeIcon.svelte';
  import ThemeModal from './ThemeModal.svelte';

  interface Props {
    vault: VaultInfo;
    themes: Theme[];
    activeTheme: Theme | null;
    navSelection: NavSelection;
    errorMessage: string | null;
    isBusy: boolean;
    onSelectNav: (selection: NavSelection) => void;
    onOpenVault: () => Promise<boolean>;
    onCreateVault: () => Promise<boolean>;
    onCreateTheme: (input: CreateThemeInput) => Promise<Theme | null>;
    onUpdateTheme: (input: UpdateThemeInput) => Promise<Theme | null>;
    onReorderThemes: (orderedIds: string[]) => Promise<boolean>;
    onDeleteTheme: (id: string) => Promise<boolean>;
    onDismissError: () => void;
  }

  let {
    vault,
    themes,
    activeTheme,
    navSelection,
    errorMessage,
    isBusy,
    onSelectNav,
    onOpenVault,
    onCreateVault,
    onCreateTheme,
    onUpdateTheme,
    onReorderThemes,
    onDeleteTheme,
    onDismissError,
  }: Props = $props();

  let switcherOpen = $state(false);
  let themeModalMode = $state<'create' | 'edit' | null>(null);
  let editingTheme = $state<Theme | null>(null);
  let deletingTheme = $state<Theme | null>(null);
  let draggedThemeId = $state<string | null>(null);
  let dragOverThemeId = $state<string | null>(null);

  const sectionHeading = $derived(
    navSelection.kind === 'all'
      ? 'All Lessons'
      : navSelection.kind === 'unassigned'
        ? 'Unassigned'
        : (activeTheme?.name ?? 'Theme')
  );

  async function handleOpenVault() {
    switcherOpen = false;
    await onOpenVault();
  }

  async function handleCreateVault() {
    switcherOpen = false;
    await onCreateVault();
  }

  function openCreateThemeModal() {
    editingTheme = null;
    themeModalMode = 'create';
  }

  function openEditThemeModal(theme: Theme) {
    editingTheme = theme;
    themeModalMode = 'edit';
  }

  function closeThemeModal() {
    themeModalMode = null;
    editingTheme = null;
  }

  async function handleThemeModalSubmit(values: { name: string; icon: string; color: string }) {
    if (themeModalMode === 'edit' && editingTheme) {
      const updated = await onUpdateTheme({
        id: editingTheme.id,
        name: values.name,
        icon: values.icon,
        color: values.color,
      });
      if (updated) {
        closeThemeModal();
      }
    } else {
      const created = await onCreateTheme(values);
      if (created) {
        closeThemeModal();
      }
    }
  }

  async function handleConfirmDeleteTheme() {
    if (!deletingTheme) {
      return;
    }
    const deleted = await onDeleteTheme(deletingTheme.id);
    if (deleted) {
      deletingTheme = null;
    }
  }

  function handleDragStart(event: DragEvent, themeId: string) {
    draggedThemeId = themeId;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', themeId);
    }
  }

  function handleDragOver(event: DragEvent, targetThemeId: string) {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (dragOverThemeId !== targetThemeId) {
      dragOverThemeId = targetThemeId;
    }
  }

  async function handleDrop(event: DragEvent, targetThemeId: string) {
    event.preventDefault();
    const sourceId = draggedThemeId ?? event.dataTransfer?.getData('text/plain') ?? null;
    draggedThemeId = null;
    dragOverThemeId = null;

    if (!sourceId || sourceId === targetThemeId) {
      return;
    }

    const ids = themes.map((t) => t.id);
    const fromIndex = ids.indexOf(sourceId);
    const toIndex = ids.indexOf(targetThemeId);
    if (fromIndex === -1 || toIndex === -1) {
      return;
    }

    const nextIds = [...ids];
    const [moved] = nextIds.splice(fromIndex, 1);
    nextIds.splice(toIndex, 0, moved);
    await onReorderThemes(nextIds);
  }

  function handleDragEnd() {
    draggedThemeId = null;
    dragOverThemeId = null;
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
          aria-current={navSelection.kind === 'all' ? 'page' : undefined}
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
          aria-current={navSelection.kind === 'unassigned' ? 'page' : undefined}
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

      <!-- Themes section -->
      <div class="mt-6">
        <div class="flex items-center justify-between px-2.5">
          <span class="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
            Themes
          </span>
          <button
            type="button"
            aria-label="New Theme"
            title="New Theme"
            onclick={openCreateThemeModal}
            class="rounded-md p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
          >
            <Plus class="h-3.5 w-3.5" />
          </button>
        </div>

        {#if themes.length === 0}
          <p class="mt-2 px-2.5 text-xs text-slate-500">No Themes yet</p>
        {:else}
          <ul class="mt-1.5 space-y-0.5">
            {#each themes as theme (theme.id)}
              {@const isActive =
                navSelection.kind === 'theme' && navSelection.themeId === theme.id}
              {@const colorOption = getThemeColorOption(theme.color)}
              <li
                data-testid="sidebar-theme-item"
                draggable="true"
                ondragstart={(e) => handleDragStart(e, theme.id)}
                ondragover={(e) => handleDragOver(e, theme.id)}
                ondrop={(e) => void handleDrop(e, theme.id)}
                ondragend={handleDragEnd}
                class="group relative flex items-center rounded-lg transition {isActive
                  ? 'bg-white/10 text-white'
                  : 'text-slate-300 hover:bg-white/5 hover:text-white'} {dragOverThemeId ===
                  theme.id && draggedThemeId !== theme.id
                  ? 'ring-2 ring-emerald-400/70'
                  : ''} {draggedThemeId === theme.id ? 'opacity-50' : ''}"
              >
                <button
                  type="button"
                  aria-current={isActive ? 'page' : undefined}
                  onclick={() => onSelectNav({ kind: 'theme', themeId: theme.id })}
                  class="flex min-w-0 flex-1 items-center gap-2.5 px-2.5 py-2 text-left text-sm font-medium"
                >
                  <ThemeIcon icon={theme.icon} class="h-4 w-4 shrink-0 {colorOption.iconClass}" />
                  <span class="truncate">{theme.name}</span>
                </button>

                <div
                  class="flex shrink-0 items-center gap-0.5 pr-1.5 opacity-0 transition group-focus-within:opacity-100 group-hover:opacity-100"
                >
                  <button
                    type="button"
                    aria-label="Edit Theme {theme.name}"
                    title="Edit Theme"
                    onclick={() => openEditThemeModal(theme)}
                    class="rounded p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
                  >
                    <Pencil class="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    aria-label="Delete Theme {theme.name}"
                    title="Delete Theme"
                    onclick={() => (deletingTheme = theme)}
                    class="rounded p-1 text-slate-400 transition hover:bg-rose-500/20 hover:text-rose-300"
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </nav>
  </aside>

  <!-- Main light content area -->
  <div class="flex min-w-0 flex-1 flex-col">
    <!-- Top bar -->
    <header
      class="flex h-14 shrink-0 items-center justify-between border-b border-slate-200 bg-white px-6"
    >
      <div class="flex min-w-0 items-center gap-2.5">
        {#if activeTheme}
          {@const activeColor = getThemeColorOption(activeTheme.color)}
          <span
            class="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg {activeColor.badgeBgClass} {activeColor.badgeTextClass}"
          >
            <ThemeIcon icon={activeTheme.icon} class="h-4 w-4" />
          </span>
        {/if}
        <h1 class="truncate text-base font-semibold tracking-tight text-slate-900">
          {sectionHeading}
        </h1>
      </div>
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
          This Vault is stored locally in <span class="font-medium text-slate-700"
            >{vault.name}</span
          >. Create your first Theme and Lesson to start organizing teaching notes, Props, and
          Assets.
        </p>
        {#if themes.length === 0}
          <button
            type="button"
            onclick={openCreateThemeModal}
            class="mt-5 inline-flex items-center gap-1.5 rounded-xl bg-slate-900 px-4 py-2 text-xs font-semibold text-white shadow-sm transition hover:bg-slate-800"
          >
            <Plus class="h-3.5 w-3.5" />
            Create First Theme
          </button>
        {/if}
      </div>
    </main>
  </div>
</div>

{#if themeModalMode}
  <ThemeModal
    mode={themeModalMode}
    theme={editingTheme}
    onSubmit={handleThemeModalSubmit}
    onClose={closeThemeModal}
  />
{/if}

{#if deletingTheme}
  <DeleteThemeDialog
    theme={deletingTheme}
    onConfirm={handleConfirmDeleteTheme}
    onClose={() => (deletingTheme = null)}
  />
{/if}
