<script lang="ts">
  import {
    BookOpen,
    Calendar,
    CalendarDays,
    ChevronDown,
    CircleDashed,
    FolderOpen,
    FolderPlus,
    GraduationCap,
    Inbox,
    Layers,
    Pencil,
    Plus,
    Search,
    Settings,
    Smartphone,
    Trash2,
  } from 'lucide-svelte';
  import { useVaultStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import type { Theme } from '$lib/types';
  import { getThemeColorOption } from '$lib/types/themeCatalog';
  import { createDragReorder } from '$lib/utils/dragReorder.svelte';
  import { popoverDismiss } from '$lib/utils/popoverDismiss';
  import DeleteThemeDialog from './DeleteThemeDialog.svelte';
  import ThemeIcon from './ThemeIcon.svelte';

  interface Props {
    localSyncRunning?: boolean;
  }

  let { localSyncRunning = false }: Props = $props();

  const vaultStore = useVaultStore();
  const shellModals = useShellModals();

  let switcherOpen = $state(false);
  let switcherTriggerEl: HTMLButtonElement | null = $state(null);
  let deletingTheme = $state<Theme | null>(null);

  const themeDrag = createDragReorder({
    getIds: () => vaultStore.themes.map((t) => t.id),
    onReorder: (nextIds) => vaultStore.reorderThemes(nextIds),
  });

  async function handleOpenVault() {
    switcherOpen = false;
    await vaultStore.openExistingVault();
  }

  async function handleCreateVault() {
    switcherOpen = false;
    await vaultStore.createNewVault();
  }

  async function handleConfirmDeleteTheme() {
    if (!deletingTheme) {
      return;
    }
    const deleted = await vaultStore.deleteTheme(deletingTheme.id);
    if (deleted) {
      deletingTheme = null;
    }
  }
</script>

<!-- Dark charcoal macOS sidebar -->
<aside class="flex w-64 shrink-0 flex-col bg-[#1e232a] text-slate-200 select-none">
  <!-- Vault switcher header -->
  <div class="relative border-b border-white/10 p-3">
    <button
      bind:this={switcherTriggerEl}
      type="button"
      data-popover-trigger="vault-switcher"
      aria-label="Switch Vault"
      aria-haspopup="menu"
      aria-expanded={switcherOpen}
      disabled={vaultStore.isBusy}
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
          <div class="truncate text-sm font-semibold text-white">
            {vaultStore.activeVault?.name ?? ''}
          </div>
          <div class="truncate text-[11px] text-slate-400">Vault</div>
        </div>
      </div>
      <ChevronDown class="h-4 w-4 shrink-0 text-slate-400" />
    </button>

    {#if switcherOpen}
      <div
        use:popoverDismiss={{
          triggerKey: 'vault-switcher',
          stopEscapePropagation: true,
          onClose: (reason) => {
            switcherOpen = false;
            if (reason === 'escape') {
              switcherTriggerEl?.focus();
            }
          },
        }}
        role="menu"
        class="lv-popover-enter origin-top absolute left-3 right-3 top-full z-20 mt-1.5 rounded-xl border border-white/10 bg-[#252b34] p-1.5 shadow-xl"
      >
        <div class="border-b border-white/10 px-2.5 py-1.5">
          <div class="text-[10px] font-semibold uppercase tracking-wider text-slate-400">
            Current Vault
          </div>
          <div
            class="mt-0.5 truncate font-mono text-[11px] text-slate-300"
            title={vaultStore.activeVault?.path ?? ''}
          >
            {vaultStore.activeVault?.path ?? ''}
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

  <!-- Subtle Command Palette trigger -->
  <div class="border-b border-white/10 px-2.5 py-2">
    <button
      type="button"
      data-testid="sidebar-command-palette-trigger"
      aria-label="Search Vault or run command (⌘K)"
      onclick={() => shellModals.openCommandPalette('search')}
      class="flex w-full items-center justify-between gap-2 rounded-lg border border-white/10 bg-white/[0.04] px-2.5 py-1.5 text-left text-xs text-slate-300 transition hover:border-white/20 hover:bg-white/10 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-500/60"
    >
      <span class="flex min-w-0 items-center gap-2">
        <Search class="h-3.5 w-3.5 shrink-0 text-slate-400" />
        <span class="truncate text-slate-300">Search Vault…</span>
      </span>
      <kbd
        class="shrink-0 rounded border border-white/15 bg-white/[0.06] px-1.5 py-0.5 font-sans text-[10px] font-medium leading-none text-slate-400"
      >
        ⌘K
      </kbd>
    </button>
  </div>

  <!-- Primary navigation -->
  <nav aria-label="Vault navigation" class="flex-1 overflow-y-auto px-2.5 py-3">
    <div class="space-y-0.5">
      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'inbox' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'inbox' })}
        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'inbox'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <span class="flex min-w-0 items-center gap-2.5">
          <Inbox class="h-4 w-4 shrink-0 text-slate-400" />
          <span class="truncate">Inbox</span>
        </span>
        {#if (vaultStore.activeVault?.inboxCount ?? 0) > 0}
          <span
            data-testid="inbox-count-badge"
            class="inline-flex min-w-[20px] items-center justify-center rounded-full bg-emerald-700 px-1.5 py-0.5 text-[11px] font-bold leading-none tabular-nums text-white"
          >
            {vaultStore.activeVault?.inboxCount}
          </span>
        {/if}
      </button>

      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'timetable' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'timetable' })}
        class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'timetable'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <CalendarDays class="h-4 w-4 shrink-0 text-slate-400" />
        <span>Timetable</span>
      </button>

      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'calendar' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'calendar' })}
        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'calendar'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <span class="flex min-w-0 items-center gap-2.5">
          <Calendar class="h-4 w-4 shrink-0 text-slate-400" />
          <span class="truncate">Calendar</span>
        </span>
        {#if vaultStore.calendar.urgentTodoCount > 0}
          <span
            data-testid="calendar-urgent-badge"
            title="{vaultStore.calendar.urgentTodoCount} {vaultStore.calendar.urgentTodoCount === 1
              ? 'Todo'
              : 'Todos'} overdue or due today"
            class="inline-flex min-w-[20px] items-center justify-center rounded-full bg-white/15 px-1.5 py-0.5 text-[11px] font-semibold leading-none tabular-nums text-slate-200"
          >
            {vaultStore.calendar.urgentTodoCount}
          </span>
        {/if}
      </button>

      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'classroom' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'classroom' })}
        class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'classroom'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <span class="flex min-w-0 items-center gap-2.5">
          <GraduationCap class="h-4 w-4 shrink-0 text-slate-400" />
          <span class="truncate">Classroom</span>
        </span>
        {#if vaultStore.classroom.sidebarUnsortedNotesCount > 0}
          <span
            data-testid="classroom-unsorted-badge"
            title="{vaultStore.classroom.sidebarUnsortedNotesCount} Unsorted {vaultStore.classroom
              .sidebarUnsortedNotesCount === 1
              ? 'Note'
              : 'Notes'} waiting"
            class="inline-flex min-w-[20px] items-center justify-center rounded-full bg-amber-500/90 px-1.5 py-0.5 text-[11px] font-bold leading-none tabular-nums text-slate-950"
          >
            {vaultStore.classroom.sidebarUnsortedNotesCount}
          </span>
        {/if}
      </button>

      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'all' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'all' })}
        class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'all'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <Layers class="h-4 w-4 text-slate-400" />
        <span>All</span>
      </button>

      <button
        type="button"
        aria-current={vaultStore.navSelection.kind === 'unassigned' ? 'page' : undefined}
        onclick={() => void vaultStore.selectNav({ kind: 'unassigned' })}
        class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium {vaultStore
          .navSelection.kind === 'unassigned'
          ? 'bg-white/10 text-white'
          : 'text-slate-300 hover:bg-white/5 hover:text-white'}"
      >
        <CircleDashed class="h-4 w-4 text-slate-400" />
        <span>No Theme</span>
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
          onclick={() => shellModals.openCreateTheme()}
          class="rounded-md p-1 text-slate-400 transition hover:bg-white/10 hover:text-white"
        >
          <Plus class="h-3.5 w-3.5" />
        </button>
      </div>

      {#if vaultStore.themes.length === 0}
        <p class="mt-2 px-2.5 text-xs text-slate-300">No Themes yet</p>
      {:else}
        <ul class="mt-1.5 space-y-0.5">
          {#each vaultStore.themes as theme (theme.id)}
            {@const isActive =
              vaultStore.navSelection.kind === 'theme' &&
              vaultStore.navSelection.themeId === theme.id}
            {@const colorOption = getThemeColorOption(theme.color)}
            <li
              data-testid="sidebar-theme-item"
              draggable="true"
              {...themeDrag.handlers(theme.id)}
              class="group relative flex items-center rounded-lg {isActive
                ? 'bg-white/10 text-white'
                : 'text-slate-300 hover:bg-white/5 hover:text-white'} {themeDrag.isDropTarget(
                theme.id
              )
                ? 'ring-2 ring-emerald-400/70'
                : ''} {themeDrag.isDragging(theme.id) ? 'opacity-50' : ''}"
            >
              <button
                type="button"
                aria-current={isActive ? 'page' : undefined}
                onkeydown={(e) => themeDrag.handleKeydown(e, theme.id)}
                onclick={() => void vaultStore.selectNav({ kind: 'theme', themeId: theme.id })}
                class="flex min-w-0 flex-1 items-center gap-2.5 px-2.5 py-2 text-left text-sm font-medium"
              >
                <ThemeIcon icon={theme.icon} class="h-4 w-4 shrink-0 {colorOption.iconClass}" />
                <span class="truncate">{theme.name}</span>
              </button>

              <div
                class="flex shrink-0 items-center gap-0.5 pr-1.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
              >
                <button
                  type="button"
                  aria-label="Edit Theme {theme.name}"
                  title="Edit Theme"
                  onclick={() => shellModals.openEditTheme(theme)}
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

  <!-- Sidebar footer: iPhone Sync & Settings -->
  <div class="space-y-0.5 border-t border-white/10 p-2.5">
    <button
      type="button"
      data-testid="sidebar-iphone-sync-button"
      onclick={() => shellModals.openSettings('iphoneSync')}
      class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-sm font-medium text-slate-300 transition hover:bg-white/5 hover:text-white"
    >
      <span class="flex min-w-0 items-center gap-2.5">
        <Smartphone class="h-4 w-4 shrink-0 text-slate-400" />
        <span class="truncate">iPhone Sync</span>
      </span>
      {#if localSyncRunning}
        <span
          data-testid="sidebar-iphone-sync-active-dot"
          title="Local Sync is running"
          class="h-2 w-2 shrink-0 rounded-full bg-emerald-400"
        ></span>
      {/if}
    </button>
    <button
      type="button"
      data-testid="sidebar-settings-button"
      onclick={() => shellModals.openSettings('printProfiles')}
      class="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm font-medium text-slate-300 transition hover:bg-white/5 hover:text-white"
    >
      <Settings class="h-4 w-4 shrink-0 text-slate-400" />
      <span>Settings</span>
    </button>
  </div>
</aside>

{#if deletingTheme}
  <DeleteThemeDialog
    theme={deletingTheme}
    onConfirm={handleConfirmDeleteTheme}
    onClose={() => (deletingTheme = null)}
  />
{/if}
