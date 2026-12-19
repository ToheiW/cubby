<script lang="ts">
  import {
    Archive,
    ArchiveRestore,
    ArrowDown,
    ArrowUp,
    BookOpen,
    CalendarRange,
    Check,
    Database,
    Plus,
    Settings2,
    Tags,
    Trash2,
    X,
  } from 'lucide-svelte';
  import { untrack } from 'svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { tryUseShellModals } from '$lib/context/shellModals';
  import type { ManageClassTab } from '$lib/types';
  import {
    CLASSROOM_COLORS,
    DEFAULT_LEARNING_DOMAIN_COLOR,
    getClassroomColorOption,
    suggestDefaultSemesterDefaults,
  } from '$lib/types/classroomCatalog';
  import { focusTrap } from '$lib/utils/focusTrap';
  import LearningDomainPlanningToggle from './LearningDomainPlanningToggle.svelte';

  interface Props {
    initialTab?: ManageClassTab;
    isBackgrounded?: boolean;
    onClose: () => void;
  }

  let { initialTab = 'classSettings', isBackgrounded = false, onClose }: Props = $props();

  const classroom = useClassroomStore();
  const shellModals = tryUseShellModals();

  const TAB_ORDER: readonly ManageClassTab[] = [
    'classSettings',
    'semesters',
    'reportSections',
    'learningDomains',
  ];

  let activeTab = $state<ManageClassTab>(untrack(() => initialTab));
  let tabRefs: Partial<Record<ManageClassTab, HTMLButtonElement | null>> = {};

  // Class settings draft state
  let lastClassId = $state<string | null>(null);
  let editClassName = $state('');
  let editAcademicYear = $state('');
  let editRadarTarget = $state(3);
  let isClassSettingsDirty = $state(false);
  let classSaveNotice = $state<string | null>(null);
  let newClassName = $state('');
  let newClassYear = $state('');
  let newClassTarget = $state(3);
  let showNewClassForm = $state(false);

  // Report section drafts
  let newSectionName = $state('');
  let newSectionDomainIds = $state<string[]>([]);
  let editingSectionId = $state<string | null>(null);
  let editingSectionName = $state('');

  // Learning domain drafts
  let newDomainName = $state('');
  let newDomainColor = $state(DEFAULT_LEARNING_DOMAIN_COLOR);
  let editingDomainId = $state<string | null>(null);
  let editingDomainName = $state('');
  let editingDomainColor = $state(DEFAULT_LEARNING_DOMAIN_COLOR);

  // Semester drafts
  const initialSemesterSuggestion = suggestDefaultSemesterDefaults();
  let newSemesterName = $state(initialSemesterSuggestion.name);
  let newSemesterStartDate = $state('');
  let newSemesterEndDate = $state('');
  let editingSemesterId = $state<string | null>(null);
  let editingSemesterName = $state('');
  let editingSemesterStartDate = $state('');
  let editingSemesterEndDate = $state('');

  let modalError = $state<string | null>(null);

  $effect(() => {
    if (activeTab === 'semesters' && !classroom.photos.hasLoaded && !classroom.photos.isLoading) {
      void classroom.photos.loadOverview();
    }
  });

  $effect(() => {
    const active = classroom.activeClass;
    const nextId = active?.id ?? null;
    const nextName = active?.name ?? '';
    const nextYear = active?.academicYear ?? '';
    const nextTarget = active?.coverageRadarTarget ?? 3;
    if (nextId !== lastClassId) {
      lastClassId = nextId;
      editClassName = nextName;
      editAcademicYear = nextYear;
      editRadarTarget = nextTarget;
      isClassSettingsDirty = false;
      classSaveNotice = null;
      editingSectionId = null;
    } else if (!isClassSettingsDirty) {
      editClassName = nextName;
      editAcademicYear = nextYear;
      editRadarTarget = nextTarget;
    }
  });

  function handleTablistKeydown(event: KeyboardEvent) {
    const idx = TAB_ORDER.indexOf(activeTab);
    if (idx === -1) {
      return;
    }
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIdx = (idx + 1) % TAB_ORDER.length;
    } else if (event.key === 'ArrowLeft') {
      nextIdx = (idx - 1 + TAB_ORDER.length) % TAB_ORDER.length;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = TAB_ORDER.length - 1;
    }
    if (nextIdx !== null) {
      event.preventDefault();
      const nextTab = TAB_ORDER[nextIdx];
      activeTab = nextTab;
      tabRefs[nextTab]?.focus();
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (isBackgrounded || event.key !== 'Escape' || event.defaultPrevented) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (editingSectionId !== null) {
      editingSectionId = null;
      return;
    }
    if (editingDomainId !== null) {
      editingDomainId = null;
      return;
    }
    if (editingSemesterId !== null) {
      editingSemesterId = null;
      return;
    }
    if (showNewClassForm) {
      showNewClassForm = false;
      return;
    }
    onClose();
  }

  function captureStoreError() {
    if (classroom.errorMessage) {
      modalError = classroom.errorMessage;
      classroom.clearError();
    }
  }

  async function handleSaveClassSettings(event: SubmitEvent) {
    event.preventDefault();
    if (!classroom.activeClass) {
      return;
    }
    modalError = null;
    classSaveNotice = null;
    const trimmedYear = editAcademicYear.trim();
    const updated = await classroom.updateClass({
      id: classroom.activeClass.id,
      name: editClassName.trim(),
      academicYear: trimmedYear || null,
      clearAcademicYear: trimmedYear.length === 0,
      coverageRadarTarget: Math.max(1, Math.floor(Number(editRadarTarget) || 3)),
    });
    if (updated) {
      isClassSettingsDirty = false;
      classSaveNotice = 'Class settings saved.';
    } else {
      captureStoreError();
    }
  }

  async function handleCreateNewClass(event: SubmitEvent) {
    event.preventDefault();
    modalError = null;
    if (!newClassName.trim()) {
      modalError = 'Class name cannot be empty.';
      return;
    }
    const created = await classroom.createClass({
      name: newClassName.trim(),
      academicYear: newClassYear.trim() || null,
      coverageRadarTarget: Math.max(1, Math.floor(Number(newClassTarget) || 3)),
    });
    if (created) {
      newClassName = '';
      newClassYear = '';
      newClassTarget = 3;
      showNewClassForm = false;
      classSaveNotice = `Created and switched to ${created.name}.`;
    } else {
      captureStoreError();
    }
  }

  async function handleArchiveActiveClass() {
    if (!classroom.activeClass) {
      return;
    }
    modalError = null;
    const archived = await classroom.setClassArchived(classroom.activeClass.id, true);
    if (!archived) {
      captureStoreError();
    }
  }

  async function handleRestoreClass(classId: string) {
    modalError = null;
    const restored = await classroom.setClassArchived(classId, false);
    if (!restored) {
      captureStoreError();
    }
  }

  function toggleNewSectionDomain(domainId: string) {
    if (newSectionDomainIds.includes(domainId)) {
      newSectionDomainIds = newSectionDomainIds.filter((id) => id !== domainId);
    } else {
      newSectionDomainIds = [...newSectionDomainIds, domainId];
    }
  }

  async function handleAddReportSection(event: SubmitEvent) {
    event.preventDefault();
    if (!classroom.activeClass) {
      return;
    }
    modalError = null;
    if (!newSectionName.trim()) {
      modalError = 'Report Section name cannot be empty.';
      return;
    }
    const created = await classroom.createReportSection({
      classId: classroom.activeClass.id,
      name: newSectionName.trim(),
      domainIds: newSectionDomainIds,
    });
    if (created) {
      newSectionName = '';
      newSectionDomainIds = [];
    } else {
      captureStoreError();
    }
  }

  function startRenameSection(sectionId: string, currentName: string) {
    editingSectionId = sectionId;
    editingSectionName = currentName;
  }

  async function handleSaveSectionRename(sectionId: string) {
    modalError = null;
    const updated = await classroom.updateReportSection({
      id: sectionId,
      name: editingSectionName.trim(),
    });
    if (updated) {
      editingSectionId = null;
    } else {
      captureStoreError();
    }
  }

  async function handleToggleSectionDomain(sectionId: string, currentDomainIds: string[], domainId: string) {
    modalError = null;
    const nextIds = currentDomainIds.includes(domainId)
      ? currentDomainIds.filter((id) => id !== domainId)
      : [...currentDomainIds, domainId];
    const updated = await classroom.setReportSectionDomains(sectionId, nextIds);
    if (!updated) {
      captureStoreError();
    }
  }

  async function handleMoveSection(index: number, delta: -1 | 1) {
    if (!classroom.activeClass) {
      return;
    }
    const targetIndex = index + delta;
    if (targetIndex < 0 || targetIndex >= classroom.reportSections.length) {
      return;
    }
    modalError = null;
    const ids = classroom.reportSections.map((s) => s.id);
    const [moved] = ids.splice(index, 1);
    ids.splice(targetIndex, 0, moved);
    const reordered = await classroom.reorderReportSections(classroom.activeClass.id, ids);
    if (!reordered) {
      captureStoreError();
    }
  }

  async function handleDeleteSection(sectionId: string) {
    modalError = null;
    const ok = await classroom.deleteReportSection(sectionId);
    if (!ok) {
      captureStoreError();
    }
  }

  async function handleAddDomain(event: SubmitEvent) {
    event.preventDefault();
    modalError = null;
    if (!newDomainName.trim()) {
      modalError = 'Learning Domain name cannot be empty.';
      return;
    }
    const created = await classroom.createLearningDomain({
      name: newDomainName.trim(),
      colorToken: newDomainColor,
    });
    if (created) {
      newDomainName = '';
      newDomainColor = DEFAULT_LEARNING_DOMAIN_COLOR;
    } else {
      captureStoreError();
    }
  }

  function startEditDomain(domainId: string, name: string, colorToken: string) {
    editingDomainId = domainId;
    editingDomainName = name;
    editingDomainColor = colorToken;
  }

  async function handleSaveDomainEdit(domainId: string) {
    modalError = null;
    const updated = await classroom.updateLearningDomain({
      id: domainId,
      name: editingDomainName.trim(),
      colorToken: editingDomainColor,
    });
    if (updated) {
      editingDomainId = null;
    } else {
      captureStoreError();
    }
  }

  async function handleDeleteDomain(domainId: string) {
    modalError = null;
    const ok = await classroom.deleteLearningDomain(domainId);
    if (!ok) {
      captureStoreError();
    }
  }

  function capturePhotosError() {
    if (classroom.photos.errorMessage) {
      modalError = classroom.photos.errorMessage;
      classroom.photos.clearError();
    }
  }

  async function handleCreateSemester(event: SubmitEvent) {
    event.preventDefault();
    modalError = null;
    const name = newSemesterName.trim();
    if (!name) {
      modalError = 'Semester name cannot be empty.';
      return;
    }
    const created = await classroom.photos.createSemester({
      name,
      startDate: newSemesterStartDate.trim() || null,
      endDate: newSemesterEndDate.trim() || null,
    });
    if (created) {
      newSemesterName = '';
      newSemesterStartDate = '';
      newSemesterEndDate = '';
    } else {
      capturePhotosError();
    }
  }

  function startEditSemester(
    semesterId: string,
    name: string,
    startDate: string | null,
    endDate: string | null
  ) {
    modalError = null;
    editingSemesterId = semesterId;
    editingSemesterName = name;
    editingSemesterStartDate = startDate ?? '';
    editingSemesterEndDate = endDate ?? '';
  }

  async function handleSaveSemesterEdit(semesterId: string) {
    modalError = null;
    const name = editingSemesterName.trim();
    if (!name) {
      modalError = 'Semester name cannot be empty.';
      return;
    }
    const startTrimmed = editingSemesterStartDate.trim();
    const endTrimmed = editingSemesterEndDate.trim();
    const updated = await classroom.photos.updateSemester({
      id: semesterId,
      name,
      startDate: startTrimmed || null,
      clearStartDate: startTrimmed.length === 0,
      endDate: endTrimmed || null,
      clearEndDate: endTrimmed.length === 0,
    });
    if (updated) {
      editingSemesterId = null;
    } else {
      capturePhotosError();
    }
  }

  async function handleToggleArchiveSemester(semesterId: string, archived: boolean) {
    modalError = null;
    const updated = await classroom.photos.setSemesterArchived(semesterId, archived);
    if (!updated) {
      capturePhotosError();
    }
  }

  async function handleDeleteSemester(semesterId: string) {
    modalError = null;
    const ok = await classroom.photos.deleteSemester(semesterId);
    if (!ok) {
      capturePhotosError();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div
  class="lv-backdrop-enter fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-[2px]"
>
  <div
    use:focusTrap={{ trap: !isBackgrounded }}
    role="dialog"
    aria-modal="true"
    aria-labelledby="manage-class-modal-title"
    data-testid="manage-class-modal"
    tabindex="-1"
    class="lv-modal-enter flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
  >
    <!-- Header -->
    <div class="flex items-center justify-between gap-3 border-b border-slate-200 px-5 py-3.5">
      <h2 id="manage-class-modal-title" class="text-base font-semibold text-slate-900">
        Manage Class
      </h2>
      <button
        type="button"
        aria-label="Close Manage Class"
        onclick={onClose}
        class="rounded-lg p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <!-- Modal tabs -->
    <div
      role="tablist"
      aria-label="Class administration sections"
      tabindex="-1"
      onkeydown={handleTablistKeydown}
      class="flex items-center gap-1 border-b border-slate-200 bg-slate-50/70 px-5 pt-2"
    >
      <button
        bind:this={tabRefs.classSettings}
        type="button"
        role="tab"
        aria-selected={activeTab === 'classSettings'}
        tabindex={activeTab === 'classSettings' ? 0 : -1}
        onclick={() => (activeTab = 'classSettings')}
        class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-semibold transition {activeTab ===
        'classSettings'
          ? 'border-emerald-600 text-slate-900'
          : 'border-transparent text-slate-500 hover:text-slate-800'}"
      >
        <Settings2 class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Class Settings</span>
      </button>
      <button
        bind:this={tabRefs.semesters}
        type="button"
        role="tab"
        aria-selected={activeTab === 'semesters'}
        tabindex={activeTab === 'semesters' ? 0 : -1}
        onclick={() => (activeTab = 'semesters')}
        class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-semibold transition {activeTab ===
        'semesters'
          ? 'border-emerald-600 text-slate-900'
          : 'border-transparent text-slate-500 hover:text-slate-800'}"
      >
        <CalendarRange class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Semesters</span>
      </button>
      <button
        bind:this={tabRefs.reportSections}
        type="button"
        role="tab"
        aria-selected={activeTab === 'reportSections'}
        tabindex={activeTab === 'reportSections' ? 0 : -1}
        onclick={() => (activeTab = 'reportSections')}
        class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-semibold transition {activeTab ===
        'reportSections'
          ? 'border-emerald-600 text-slate-900'
          : 'border-transparent text-slate-500 hover:text-slate-800'}"
      >
        <BookOpen class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Report Sections</span>
      </button>
      <button
        bind:this={tabRefs.learningDomains}
        type="button"
        role="tab"
        aria-selected={activeTab === 'learningDomains'}
        tabindex={activeTab === 'learningDomains' ? 0 : -1}
        onclick={() => (activeTab = 'learningDomains')}
        class="inline-flex items-center gap-1.5 border-b-2 px-3 py-2 text-xs font-semibold transition {activeTab ===
        'learningDomains'
          ? 'border-emerald-600 text-slate-900'
          : 'border-transparent text-slate-500 hover:text-slate-800'}"
      >
        <Tags class="h-3.5 w-3.5" aria-hidden="true" />
        <span>Learning Domains</span>
      </button>
    </div>

    <!-- Body -->
    <div class="flex-1 overflow-y-auto p-5">
      {#if modalError}
        <div
          role="alert"
          class="mb-4 rounded-xl border border-rose-200 bg-rose-50 px-3.5 py-2.5 text-xs font-medium text-rose-700"
        >
          {modalError}
        </div>
      {/if}

      {#if activeTab === 'classSettings'}
        <div class="space-y-6">
          {#if classroom.hasMultipleActiveClasses}
            <div class="rounded-xl border border-slate-200 bg-slate-50/70 p-3.5">
              <label for="active-class-switcher" class="block text-xs font-semibold text-slate-700">
                Active Class
              </label>
              <select
                id="active-class-switcher"
                value={classroom.activeClass?.id ?? ''}
                onchange={(e) =>
                  void classroom.selectActiveClass((e.currentTarget as HTMLSelectElement).value)}
                class="mt-1.5 w-full rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
              >
                {#each classroom.activeClasses as cls (cls.id)}
                  <option value={cls.id}>
                    {cls.name}{cls.academicYear ? ` (${cls.academicYear})` : ''}
                  </option>
                {/each}
              </select>
            </div>
          {/if}

          {#if classroom.activeClass}
            <form onsubmit={handleSaveClassSettings} class="space-y-3.5">
              <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
                <div class="sm:col-span-2">
                  <label for="manage-class-name" class="block text-xs font-semibold text-slate-700">
                    Class name
                  </label>
                  <input
                    id="manage-class-name"
                    data-autofocus
                    type="text"
                    required
                    bind:value={editClassName}
                    oninput={() => {
                      isClassSettingsDirty = true;
                      classSaveNotice = null;
                    }}
                    class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                  />
                </div>
                <div>
                  <label
                    for="manage-academic-year"
                    class="block text-xs font-semibold text-slate-700"
                  >
                    Academic year
                  </label>
                  <input
                    id="manage-academic-year"
                    type="text"
                    placeholder="2026–27"
                    bind:value={editAcademicYear}
                    oninput={() => {
                      isClassSettingsDirty = true;
                      classSaveNotice = null;
                    }}
                    class="mt-1 w-full rounded-xl border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                  />
                </div>
              </div>

              <div class="flex flex-wrap items-end justify-between gap-3">
                <div>
                  <label
                    for="manage-radar-target"
                    class="block text-xs font-semibold text-slate-700"
                  >
                    Coverage Radar target
                  </label>
                  <input
                    id="manage-radar-target"
                    type="number"
                    min="1"
                    max="50"
                    bind:value={editRadarTarget}
                    oninput={() => {
                      isClassSettingsDirty = true;
                      classSaveNotice = null;
                    }}
                    class="mt-1 w-24 rounded-xl border border-slate-200 px-3 py-1.5 text-sm tabular-nums text-slate-900 focus:border-emerald-600 focus:outline-none focus:ring-2 focus:ring-emerald-600/20"
                  />
                </div>

                <div class="flex items-center gap-2">
                  {#if classSaveNotice}
                    <span class="text-xs font-medium text-emerald-700">{classSaveNotice}</span>
                  {/if}
                  <button
                    type="submit"
                    disabled={classroom.isMutating}
                    class="rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
                  >
                    Save Class Settings
                  </button>
                </div>
              </div>
            </form>

            <div class="flex items-center justify-between border-t border-slate-100 pt-4">
              <div>
                <div class="text-xs font-semibold text-slate-800">Archive this Class</div>
                <p class="text-[11px] text-slate-500">
                  Keeps all Students, Observations, and Monthly Reports for end-of-year records.
                </p>
              </div>
              <button
                type="button"
                disabled={classroom.isMutating}
                onclick={() => void handleArchiveActiveClass()}
                class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50 disabled:opacity-60"
              >
                <Archive class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                <span>Archive Class</span>
              </button>
            </div>
          {/if}

          <!-- Create new class -->
          <div class="border-t border-slate-100 pt-4">
            {#if !showNewClassForm}
              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onclick={() => (showNewClassForm = true)}
                  class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
                >
                  <Plus class="h-3.5 w-3.5" aria-hidden="true" />
                  <span>Create New Class…</span>
                </button>

                {#if shellModals}
                  <button
                    type="button"
                    data-testid="manage-class-legacy-import-button"
                    onclick={() =>
                      shellModals.openLegacyImport({
                        initialTargetClassId: classroom.activeClass?.id ?? null,
                      })}
                    class="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-50"
                  >
                    <Database class="h-3.5 w-3.5 text-slate-500" aria-hidden="true" />
                    <span>Import Legacy Data…</span>
                  </button>
                {/if}
              </div>
            {:else}
              <form
                onsubmit={handleCreateNewClass}
                class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
              >
                <div class="text-xs font-semibold text-slate-800">New Class</div>
                <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                  <input
                    type="text"
                    required
                    aria-label="New Class name"
                    placeholder="Class name (e.g. K1 Foxes)"
                    bind:value={newClassName}
                    class="sm:col-span-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
                  />
                  <input
                    type="text"
                    aria-label="New Class academic year"
                    placeholder="Academic year"
                    bind:value={newClassYear}
                    class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
                  />
                </div>
                <div class="flex items-center justify-between gap-2">
                  <label class="flex items-center gap-2 text-xs text-slate-600">
                    <span>Radar target:</span>
                    <input
                      type="number"
                      min="1"
                      max="50"
                      bind:value={newClassTarget}
                      class="w-16 rounded-lg border border-slate-200 bg-white px-2 py-1 text-xs tabular-nums"
                    />
                  </label>
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => (showNewClassForm = false)}
                      class="rounded-lg px-2.5 py-1 text-xs font-medium text-slate-600 hover:bg-slate-200/60"
                    >
                      Cancel
                    </button>
                    <button
                      type="submit"
                      disabled={classroom.isMutating}
                      class="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
                    >
                      Create Class
                    </button>
                  </div>
                </div>
              </form>
            {/if}
          </div>

          <!-- Archived classes -->
          {#if classroom.archivedClasses.length > 0}
            <div class="border-t border-slate-100 pt-4">
              <h3 class="text-xs font-semibold uppercase tracking-wider text-slate-500">
                Archived Classes
              </h3>
              <ul class="mt-2 divide-y divide-slate-100 rounded-xl border border-slate-200">
                {#each classroom.archivedClasses as cls (cls.id)}
                  <li class="flex items-center justify-between gap-2 px-3.5 py-2 text-xs">
                    <div class="min-w-0">
                      <span class="font-medium text-slate-800">{cls.name}</span>
                      {#if cls.academicYear}
                        <span class="ml-1.5 text-slate-500">({cls.academicYear})</span>
                      {/if}
                    </div>
                    <button
                      type="button"
                      disabled={classroom.isMutating}
                      onclick={() => void handleRestoreClass(cls.id)}
                      class="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 hover:bg-slate-50"
                    >
                      <ArchiveRestore class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
                      <span>Restore</span>
                    </button>
                  </li>
                {/each}
              </ul>
            </div>
          {/if}
        </div>
      {:else if activeTab === 'semesters'}
        <!-- Semesters (Vault-level) -->
        <div data-testid="manage-semesters-panel" class="space-y-5">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <p class="flex-1 text-xs text-slate-600">
              <strong>Semesters</strong> organize Photo Activities and Semester Photo Reports across
              your Vault. Cubby quietly selects the active Semester matching today’s date.
            </p>
            {#if shellModals}
              <button
                type="button"
                data-testid="manage-storage-link"
                onclick={() => {
                  onClose();
                  shellModals.openSettings('classroomStorage');
                }}
                class="shrink-0 text-xs font-semibold text-emerald-700 hover:text-emerald-900 hover:underline"
              >
                Manage Storage…
              </button>
            {/if}
          </div>

          {#if classroom.photos.semesters.length > 0}
            <ul
              data-testid="semesters-list"
              class="divide-y divide-slate-100 rounded-xl border border-slate-200 bg-white"
            >
              {#each classroom.photos.semesters as sem (sem.id)}
                {@const isActive = classroom.photos.activeSemester?.id === sem.id}
                <li
                  data-testid="semester-item-{sem.id}"
                  class="px-3.5 py-2.5 {sem.archived ? 'bg-slate-50/70 opacity-75' : ''}"
                >
                  {#if editingSemesterId === sem.id}
                    <div class="space-y-2.5">
                      <input
                        type="text"
                        aria-label="Edit Semester name"
                        bind:value={editingSemesterName}
                        class="w-full rounded-lg border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900"
                      />
                      <div class="grid grid-cols-2 gap-2">
                        <label class="text-[11px] font-medium text-slate-600">
                          <span>Start date</span>
                          <input
                            type="date"
                            aria-label="Edit Semester start date"
                            bind:value={editingSemesterStartDate}
                            class="mt-0.5 w-full rounded-lg border border-slate-300 px-2 py-1 text-xs text-slate-900"
                          />
                        </label>
                        <label class="text-[11px] font-medium text-slate-600">
                          <span>End date</span>
                          <input
                            type="date"
                            aria-label="Edit Semester end date"
                            bind:value={editingSemesterEndDate}
                            class="mt-0.5 w-full rounded-lg border border-slate-300 px-2 py-1 text-xs text-slate-900"
                          />
                        </label>
                      </div>
                      <div class="flex items-center justify-end gap-2">
                        <button
                          type="button"
                          onclick={() => (editingSemesterId = null)}
                          class="rounded-lg px-2.5 py-1 text-xs text-slate-500 hover:bg-slate-100"
                        >
                          Cancel
                        </button>
                        <button
                          type="button"
                          disabled={classroom.photos.isMutating}
                          onclick={() => void handleSaveSemesterEdit(sem.id)}
                          class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white disabled:opacity-60"
                        >
                          <Check class="h-3 w-3" />
                          Save
                        </button>
                      </div>
                    </div>
                  {:else}
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="min-w-0">
                        <div class="flex items-center gap-2">
                          <span class="truncate text-sm font-semibold text-slate-900">
                            {sem.name}
                          </span>
                          {#if isActive && !sem.archived}
                            <span
                              class="inline-flex items-center rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700"
                            >
                              Active
                            </span>
                          {/if}
                          {#if sem.archived}
                            <span
                              class="inline-flex items-center rounded-full bg-slate-200 px-2 py-0.5 text-[10px] font-semibold text-slate-600"
                            >
                              Archived
                            </span>
                          {/if}
                        </div>
                        {#if sem.startDate || sem.endDate}
                          <div class="mt-0.5 text-[11px] text-slate-500 tabular-nums">
                            {sem.startDate ?? 'Open'} – {sem.endDate ?? 'Open'}
                          </div>
                        {/if}
                      </div>

                      <div class="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          onclick={() =>
                            startEditSemester(sem.id, sem.name, sem.startDate, sem.endDate)}
                          class="rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
                        >
                          Edit
                        </button>
                        <button
                          type="button"
                          disabled={classroom.photos.isMutating}
                          onclick={() => void handleToggleArchiveSemester(sem.id, !sem.archived)}
                          class="rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 disabled:opacity-50"
                        >
                          {sem.archived ? 'Unarchive' : 'Archive'}
                        </button>
                        <button
                          type="button"
                          aria-label="Delete semester {sem.name}"
                          disabled={classroom.photos.isMutating}
                          onclick={() => void handleDeleteSemester(sem.id)}
                          class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600 disabled:opacity-50"
                        >
                          <Trash2 class="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p class="rounded-xl border border-dashed border-slate-200 bg-slate-50/70 p-4 text-xs text-slate-500">
              No Semesters yet. Create one below to start organizing Photo Activities.
            </p>
          {/if}

          <form
            onsubmit={handleCreateSemester}
            class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
          >
            <div class="text-xs font-semibold text-slate-800">New Semester</div>
            <div>
              <label for="new-semester-name" class="block text-[11px] font-medium text-slate-600">
                Semester name
              </label>
              <input
                id="new-semester-name"
                type="text"
                required
                placeholder="e.g. 2026–27 Fall"
                bind:value={newSemesterName}
                class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
              />
            </div>
            <div class="grid grid-cols-2 gap-2.5">
              <div>
                <label
                  for="new-semester-start"
                  class="block text-[11px] font-medium text-slate-600"
                >
                  Start date <span class="font-normal text-slate-400">(optional)</span>
                </label>
                <input
                  id="new-semester-start"
                  type="date"
                  bind:value={newSemesterStartDate}
                  class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
                />
              </div>
              <div>
                <label for="new-semester-end" class="block text-[11px] font-medium text-slate-600">
                  End date <span class="font-normal text-slate-400">(optional)</span>
                </label>
                <input
                  id="new-semester-end"
                  type="date"
                  bind:value={newSemesterEndDate}
                  class="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
                />
              </div>
            </div>
            <div class="flex justify-end">
              <button
                type="submit"
                disabled={classroom.photos.isMutating}
                class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
              >
                <Plus class="h-3.5 w-3.5" />
                <span>Add Semester</span>
              </button>
            </div>
          </form>
        </div>
      {:else if activeTab === 'reportSections'}
        <div class="space-y-5">
          <p class="text-xs text-slate-600">
            Configure the ordered headings used in <strong>Report Studio</strong> and choose which
            <strong>Learning Domains</strong> collate into each section.
          </p>

          {#if !classroom.activeClass}
            <p class="text-xs text-slate-500">Create or restore an active Class first.</p>
          {:else}
            <ul data-testid="report-sections-list" class="space-y-2.5">
              {#each classroom.reportSections as section, index (section.id)}
                <li
                  data-testid="report-section-item-{section.id}"
                  class="rounded-xl border border-slate-200 bg-white p-3"
                >
                  <div class="flex items-center justify-between gap-2">
                    {#if editingSectionId === section.id}
                      <div class="flex flex-1 items-center gap-2">
                        <input
                          type="text"
                          aria-label="Rename Report Section"
                          bind:value={editingSectionName}
                          class="flex-1 rounded-lg border border-slate-300 px-2.5 py-1 text-xs text-slate-900"
                        />
                        <button
                          type="button"
                          onclick={() => void handleSaveSectionRename(section.id)}
                          class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white"
                        >
                          <Check class="h-3 w-3" />
                          Save
                        </button>
                        <button
                          type="button"
                          onclick={() => (editingSectionId = null)}
                          class="rounded-lg px-2 py-1 text-xs text-slate-500 hover:bg-slate-100"
                        >
                          Cancel
                        </button>
                      </div>
                    {:else}
                      <div class="flex min-w-0 items-center gap-2">
                        <span class="text-xs font-bold tabular-nums text-slate-400">
                          {index + 1}.
                        </span>
                        <span class="truncate text-sm font-semibold text-slate-900">
                          {section.name}
                        </span>
                      </div>

                      <div class="flex shrink-0 items-center gap-1">
                        <button
                          type="button"
                          aria-label="Move {section.name} up"
                          disabled={index === 0 || classroom.isMutating}
                          onclick={() => void handleMoveSection(index, -1)}
                          class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-30"
                        >
                          <ArrowUp class="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          aria-label="Move {section.name} down"
                          disabled={index === classroom.reportSections.length - 1 ||
                            classroom.isMutating}
                          onclick={() => void handleMoveSection(index, 1)}
                          class="rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700 disabled:opacity-30"
                        >
                          <ArrowDown class="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onclick={() => startRenameSection(section.id, section.name)}
                          class="rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
                        >
                          Rename
                        </button>
                        <button
                          type="button"
                          aria-label="Delete section {section.name}"
                          disabled={classroom.isMutating}
                          onclick={() => void handleDeleteSection(section.id)}
                          class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
                        >
                          <Trash2 class="h-3.5 w-3.5" />
                        </button>
                      </div>
                    {/if}
                  </div>

                  <!-- Mapped Learning Domains -->
                  <div class="mt-2.5 flex flex-wrap gap-1.5">
                    {#each classroom.learningDomains as domain (domain.id)}
                      {@const mapped = section.domainIds.includes(domain.id)}
                      {@const color = getClassroomColorOption(domain.colorToken)}
                      <button
                        type="button"
                        aria-pressed={mapped}
                        disabled={classroom.isMutating}
                        onclick={() =>
                          void handleToggleSectionDomain(section.id, section.domainIds, domain.id)}
                        class="inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium transition {mapped
                          ? `${color.badgeBgClass} ${color.badgeTextClass} border-transparent`
                          : 'border-slate-200 bg-white text-slate-500 hover:border-slate-300 hover:text-slate-800'}"
                      >
                        <span class="h-1.5 w-1.5 rounded-full {color.swatchClass}"></span>
                        <span>{domain.name}</span>
                      </button>
                    {/each}
                  </div>
                </li>
              {/each}
            </ul>

            <!-- Add section form -->
            <form
              onsubmit={handleAddReportSection}
              class="space-y-3 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
            >
              <div class="text-xs font-semibold text-slate-800">Add Report Section</div>
              <div class="flex gap-2">
                <input
                  type="text"
                  aria-label="New Report Section name"
                  placeholder="e.g. Phonics & Reading"
                  bind:value={newSectionName}
                  class="flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
                />
                <button
                  type="submit"
                  disabled={classroom.isMutating}
                  class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
                >
                  <Plus class="h-3.5 w-3.5" />
                  <span>Add Section</span>
                </button>
              </div>
              <div class="flex flex-wrap gap-1.5">
                {#each classroom.learningDomains as domain (domain.id)}
                  {@const selected = newSectionDomainIds.includes(domain.id)}
                  {@const color = getClassroomColorOption(domain.colorToken)}
                  <button
                    type="button"
                    aria-pressed={selected}
                    onclick={() => toggleNewSectionDomain(domain.id)}
                    class="inline-flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium transition {selected
                      ? `${color.badgeBgClass} ${color.badgeTextClass} border-transparent`
                      : 'border-slate-200 bg-white text-slate-500 hover:text-slate-800'}"
                  >
                    <span class="h-1.5 w-1.5 rounded-full {color.swatchClass}"></span>
                    <span>{domain.name}</span>
                  </button>
                {/each}
              </div>
            </form>
          {/if}
        </div>
      {:else}
        <!-- Learning Domains (Vault-level) -->
        <div class="space-y-5">
          <p class="text-xs text-slate-600">
            <strong>Learning Domains</strong> are shared across your Vault and attached to
            Observations using <code class="rounded bg-slate-100 px-1 py-0.5">#domain</code>.
          </p>

          <ul data-testid="learning-domains-list" class="divide-y divide-slate-100 rounded-xl border border-slate-200 bg-white">
            {#each classroom.learningDomains as domain (domain.id)}
              {@const color = getClassroomColorOption(domain.colorToken)}
              <li class="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
                {#if editingDomainId === domain.id}
                  <div class="flex flex-1 flex-wrap items-center gap-2">
                    <input
                      type="text"
                      aria-label="Edit Learning Domain name"
                      bind:value={editingDomainName}
                      class="min-w-[140px] flex-1 rounded-lg border border-slate-300 px-2.5 py-1 text-xs text-slate-900"
                    />
                    <select
                      aria-label="Edit Learning Domain color"
                      bind:value={editingDomainColor}
                      class="rounded-lg border border-slate-300 bg-white px-2 py-1 text-xs text-slate-800"
                    >
                      {#each CLASSROOM_COLORS as opt (opt.id)}
                        <option value={opt.id}>{opt.label}</option>
                      {/each}
                    </select>
                    <button
                      type="button"
                      onclick={() => void handleSaveDomainEdit(domain.id)}
                      class="rounded-lg bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white"
                    >
                      Save
                    </button>
                    <button
                      type="button"
                      onclick={() => (editingDomainId = null)}
                      class="rounded-lg px-2 py-1 text-xs text-slate-500 hover:bg-slate-100"
                    >
                      Cancel
                    </button>
                  </div>
                {:else}
                  <div class="flex items-center gap-2.5">
                    <span class="h-3 w-3 rounded-full {color.swatchClass}"></span>
                    <span class="text-sm font-medium text-slate-900">{domain.name}</span>
                  </div>
                  <div class="flex flex-wrap items-center gap-3">
                    <LearningDomainPlanningToggle
                      {domain}
                      disabled={classroom.isMutating}
                      onToggle={async (nextIncluded) => {
                        modalError = null;
                        const updated = await classroom.updateLearningDomain({
                          id: domain.id,
                          includeInPlanning: nextIncluded,
                        });
                        if (!updated) {
                          captureStoreError();
                        }
                      }}
                    />
                    <div class="flex items-center gap-1">
                      <button
                        type="button"
                        onclick={() =>
                          startEditDomain(domain.id, domain.name, domain.colorToken)}
                        class="rounded-md px-2 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
                      >
                        Edit
                      </button>
                      <button
                        type="button"
                        aria-label="Delete domain {domain.name}"
                        disabled={classroom.isMutating}
                        onclick={() => void handleDeleteDomain(domain.id)}
                        class="rounded-md p-1 text-slate-400 transition hover:bg-rose-50 hover:text-rose-600"
                      >
                        <Trash2 class="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>

          <!-- Add domain form -->
          <form
            onsubmit={handleAddDomain}
            class="flex flex-wrap items-center gap-2 rounded-xl border border-slate-200 bg-slate-50/70 p-3.5"
          >
            <input
              type="text"
              aria-label="New Learning Domain name"
              placeholder="New Learning Domain (e.g. Phonics)"
              bind:value={newDomainName}
              class="min-w-[160px] flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-900"
            />
            <select
              aria-label="New Learning Domain color"
              bind:value={newDomainColor}
              class="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            >
              {#each CLASSROOM_COLORS as opt (opt.id)}
                <option value={opt.id}>{opt.label}</option>
              {/each}
            </select>
            <button
              type="submit"
              disabled={classroom.isMutating}
              class="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white hover:bg-slate-800 disabled:opacity-60"
            >
              <Plus class="h-3.5 w-3.5" />
              <span>Add Domain</span>
            </button>
          </form>
        </div>
      {/if}
    </div>
  </div>
</div>
