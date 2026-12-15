<script lang="ts">
  import { ArrowRight, Database, Sparkles } from 'lucide-svelte';
  import { useShellModals } from '$lib/context/shellModals';

  const shellModals = useShellModals();
</script>

<div data-testid="classroom-settings-panel" class="space-y-6">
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
