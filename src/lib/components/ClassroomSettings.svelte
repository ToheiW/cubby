<script lang="ts">
  import { ArrowRight, Database, Sparkles, Tag } from 'lucide-svelte';
  import { useClassroomStore } from '$lib/context/appContext';
  import { useShellModals } from '$lib/context/shellModals';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import LearningDomainPlanningToggle from './LearningDomainPlanningToggle.svelte';

  const classroom = useClassroomStore();
  const shellModals = useShellModals();

  $effect(() => {
    if (!classroom.hasLoaded && !classroom.isLoading) {
      void classroom.loadWorkspace();
    }
  });
</script>

<div data-testid="classroom-settings-panel" class="space-y-6">
  <!-- Learning Domains AI Planning filter (ADR-0021) -->
  <section
    data-testid="classroom-settings-learning-domains"
    class="rounded-2xl border border-slate-200 bg-slate-50/70 p-4"
  >
    <div class="flex items-start gap-3">
      <div
        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-emerald-50 text-emerald-700"
      >
        <Tag class="h-5 w-5" aria-hidden="true" />
      </div>
      <div class="min-w-0 flex-1">
        <h3 class="text-sm font-semibold text-slate-900">
          Learning Domains &amp; AI planning
        </h3>
        <p class="mt-1 text-xs leading-relaxed text-slate-600">
          Choose which <strong>Learning Domains</strong> feed into AI lesson planning insights.
          Routine care domains such as <em>Self-Help</em> stay off by default so they remain in
          <strong>Monthly Reports</strong> without adding noise to planning.
        </p>

        {#if classroom.learningDomains.length > 0}
          <ul
            data-testid="settings-learning-domains-list"
            class="mt-3 divide-y divide-slate-100 rounded-xl border border-slate-200 bg-white"
          >
            {#each classroom.learningDomains as domain (domain.id)}
              {@const color = getClassroomColorOption(domain.colorToken)}
              <li class="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
                <div class="flex items-center gap-2.5">
                  <span class="h-2.5 w-2.5 rounded-full {color.swatchClass}"></span>
                  <span class="text-xs font-medium text-slate-900">{domain.name}</span>
                </div>
                <LearningDomainPlanningToggle
                  {domain}
                  disabled={classroom.isMutating}
                  onToggle={async (nextIncluded) => {
                    await classroom.updateLearningDomain({
                      id: domain.id,
                      includeInPlanning: nextIncluded,
                    });
                  }}
                />
              </li>
            {/each}
          </ul>
        {:else if classroom.isLoading}
          <p class="mt-3 text-xs text-slate-500">Loading Learning Domains…</p>
        {:else}
          <p class="mt-3 text-xs text-slate-500">
            Learning Domains will appear here once Classroom is initialized.
          </p>
        {/if}
      </div>
    </div>
  </section>

  <section class="rounded-2xl border border-slate-200 bg-slate-50/70 p-4">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="flex min-w-0 flex-1 items-start gap-3">
        <div
          class="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-emerald-50 text-emerald-700"
        >
          <Database class="h-5 w-5" aria-hidden="true" />
        </div>
        <div class="min-w-0">
          <h3 class="text-sm font-semibold text-slate-900">
            Import from FieldNotes &amp; Photo Coverage
          </h3>
          <p class="mt-1 text-xs leading-relaxed text-slate-600">
            Migrate your standalone <strong>FieldNotes</strong> (<code class="rounded bg-white px-1 py-0.5 text-[11px]">fieldnotes.db</code>)
            and <strong>Photo Coverage</strong> (<code class="rounded bg-white px-1 py-0.5 text-[11px]">PhotoVault/</code>)
            into Cubby in one pass using strictly read-only WAL-safe copies.
          </p>
          <div class="mt-2 inline-flex items-center gap-1.5 text-[11px] font-medium text-slate-500">
            <Sparkles class="h-3.5 w-3.5 text-emerald-600" aria-hidden="true" />
            <span>Auto-detects default macOS paths and merges rosters cleanly before writing.</span>
          </div>
        </div>
      </div>

      <button
        type="button"
        data-testid="settings-open-legacy-import-button"
        onclick={() => shellModals.openLegacyImport()}
        class="inline-flex shrink-0 items-center gap-1.5 rounded-xl bg-slate-900 px-3.5 py-2 text-xs font-semibold text-white shadow-xs transition hover:bg-slate-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
      >
        <span>Import Legacy Data…</span>
        <ArrowRight class="h-3.5 w-3.5" aria-hidden="true" />
      </button>
    </div>
  </section>
</div>
