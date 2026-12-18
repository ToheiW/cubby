<script lang="ts">
  import { AlertTriangle, Hash, Plus, Sparkles, User, Users } from 'lucide-svelte';
  import { getClassroomColorOption } from '$lib/types/classroomCatalog';
  import type { QuickCaptureController } from '$lib/utils/quickCapture.svelte';

  interface Props {
    controller: QuickCaptureController;
    onApplySuggestion: (index: number) => void;
    onApplyResolvedText: (resolvedText: string) => void;
    listId?: string;
    compact?: boolean;
  }

  let { listId, controller, onApplySuggestion, onApplyResolvedText, compact = false }: Props = $props();
</script>

{#if controller.mode === 'observation'}
  <!-- Rust-backed @Student / #domain autocomplete dropdown -->
  {#if controller.suggestions.length > 0}
    <div
      id={listId}
      role="listbox"
      aria-label="Quick capture suggestions"
      data-testid="quick-capture-autocomplete"
      class="rounded-xl border border-slate-200 bg-white p-1 shadow-lg ring-1 ring-slate-900/5"
    >
      {#each controller.suggestions as suggestion, idx (suggestion.kind + ':' + suggestion.id)}
        {@const active = idx === controller.clampedSuggestionIndex}
        {@const color = getClassroomColorOption(suggestion.color)}
        <button
          type="button"
          id={listId ? listId + '-' + idx : undefined}
          role="option"
          aria-selected={active}
          data-testid="quick-capture-suggestion"
          onmousedown={(e) => {
            e.preventDefault();
            onApplySuggestion(idx);
          }}
          class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition {active
            ? 'bg-emerald-50 text-slate-950 ring-1 ring-emerald-200/80'
            : 'text-slate-700 hover:bg-slate-50'}"
        >
          <span class="flex min-w-0 items-center gap-2">
            {#if suggestion.kind === 'student'}
              <span
                class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full {color.avatarBgClass} {color.avatarTextClass}"
              >
                <User class="h-3 w-3" aria-hidden="true" />
              </span>
              <span class="truncate font-semibold text-slate-900">@{suggestion.label}</span>
              {#if suggestion.secondaryLabel}
                <span class="truncate text-slate-500">{suggestion.secondaryLabel}</span>
              {/if}
            {:else}
              <span
                class="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-md {color.badgeBgClass} {color.badgeTextClass}"
              >
                <Hash class="h-3 w-3" aria-hidden="true" />
              </span>
              <span class="truncate font-semibold text-slate-900">#{suggestion.label}</span>
            {/if}
          </span>
          <span class="shrink-0 text-[10px] font-medium text-slate-600">
            {suggestion.kind === 'student' ? 'Student' : 'Domain'}
          </span>
        </button>
      {/each}
    </div>
  {/if}

  <!-- Ambiguous @mention 1-click disambiguation pills (blocks save until resolved) -->
  {#each controller.ambiguousItems as item (item.rawToken)}
    <div
      role="status"
      data-testid="quick-capture-ambiguous"
      class="rounded-xl border border-amber-200 bg-amber-50/90 px-3 py-2 text-xs text-amber-950"
    >
      <div class="flex items-center gap-1.5 font-semibold text-amber-900">
        <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
        <span>Ambiguous mention <code class="font-mono">{item.rawToken}</code> — pick a Student or keep as plain text:</span>
      </div>
      <div class="mt-2 flex flex-wrap items-center gap-1.5">
        {#each item.candidates as candidate (candidate.studentId)}
          <button
            type="button"
            data-testid={`disambiguate-candidate-${candidate.studentId}`}
            onclick={() => onApplyResolvedText(candidate.resolvedText)}
            class="inline-flex items-center gap-1 rounded-full border border-amber-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-900 shadow-2xs transition hover:border-emerald-400 hover:bg-emerald-50"
          >
            <span>@{candidate.shortName}</span>
            {#if candidate.fullName !== candidate.shortName}
              <span class="font-normal text-slate-500">({candidate.fullName})</span>
            {/if}
          </button>
        {/each}
        <button
          type="button"
          data-testid="disambiguate-plain-text"
          onclick={() => onApplyResolvedText(item.plainTextResolvedText)}
          class="inline-flex items-center rounded-full border border-slate-200 bg-white/80 px-2.5 py-1 text-xs font-medium text-slate-600 transition hover:bg-slate-100 hover:text-slate-900"
        >
          Keep as plain text
        </button>
      </div>
    </div>
  {/each}

  <!-- Unmatched @mention guardrail -->
  {#each controller.unmatchedMentions as item (item.rawToken)}
    <div
      role="status"
      data-testid="quick-capture-unmatched-mention"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50/80 px-3 py-2 text-xs text-amber-950"
    >
      <span class="flex items-center gap-1.5">
        <AlertTriangle class="h-3.5 w-3.5 shrink-0 text-amber-600" aria-hidden="true" />
        <span>No active Student matches <code class="font-mono font-semibold">{item.rawToken}</code>.</span>
      </span>
      <button
        type="button"
        data-testid="unmatched-mention-plain-text"
        onclick={() => onApplyResolvedText(item.plainTextResolvedText)}
        class="inline-flex items-center rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-100"
      >
        Keep as plain text
      </button>
    </div>
  {/each}

  <!-- Unknown #domain explicit prompt -->
  {#each controller.unknownDomains as item (item.name)}
    <div
      role="status"
      data-testid="quick-capture-unknown-domain"
      class="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-sky-200 bg-sky-50/90 px-3 py-2 text-xs text-sky-950"
    >
      <span class="flex items-center gap-1.5">
        <Hash class="h-3.5 w-3.5 shrink-0 text-sky-600" aria-hidden="true" />
        <span>Unknown Learning Domain <strong class="font-semibold">#{item.name}</strong></span>
      </span>
      <div class="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          data-testid={`create-unknown-domain-${item.name}`}
          disabled={controller.isCreatingDomain !== null}
          onclick={() => void controller.createUnknownDomain(item.name)}
          class="inline-flex items-center gap-1 rounded-full bg-slate-900 px-2.5 py-1 text-xs font-semibold text-white transition hover:bg-slate-800 disabled:opacity-60"
        >
          <Plus class="h-3 w-3" aria-hidden="true" />
          <span>Create Learning Domain</span>
        </button>
        <button
          type="button"
          data-testid={`plain-text-unknown-domain-${item.name}`}
          onclick={() => onApplyResolvedText(item.plainTextResolvedText)}
          class="inline-flex items-center rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-100"
        >
          Keep as plain text
        </button>
      </div>
    </div>
  {/each}

  <!-- Live clean-prose preview + attributed Students & Learning Domains -->
  {#if controller.rawText.trim().length > 0 && controller.analysis}
    <div
      data-testid="quick-capture-preview"
      class="rounded-xl border border-slate-200/80 bg-slate-50/80 {compact ? 'px-3 py-2' : 'px-3.5 py-2.5'}"
    >
      <div class="flex flex-wrap items-center gap-1.5">
        <span class="inline-flex items-center gap-1 text-[10px] font-semibold uppercase tracking-wider text-slate-600">
          <Sparkles class="h-3 w-3 text-emerald-600" aria-hidden="true" />
          Preview
        </span>

        {#if controller.resolvedStudents.length > 0}
          {#each controller.resolvedStudents as student (student.id)}
            {@const color = getClassroomColorOption(student.avatarColor)}
            <span
              data-testid="preview-student-pill"
              class="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold {color.badgeBgClass} {color.badgeTextClass}"
            >
              {student.shortName}
            </span>
          {/each}
        {:else if controller.isWholeClass}
          <span
            data-testid="preview-whole-class-pill"
            class="inline-flex items-center gap-1 rounded-full bg-slate-200/80 px-2 py-0.5 text-[11px] font-medium text-slate-700"
          >
            <Users class="h-3 w-3" aria-hidden="true" />
            Whole Class
          </span>
        {/if}

        {#each controller.resolvedDomains as domain (domain.id)}
          {@const color = getClassroomColorOption(domain.colorToken)}
          <span
            data-testid="preview-domain-pill"
            class="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-semibold {color.badgeBgClass} {color.badgeTextClass}"
          >
            #{domain.name}
          </span>
        {/each}
      </div>

      <p
        data-testid="quick-capture-clean-prose"
        class="mt-1 whitespace-pre-wrap text-xs leading-relaxed {controller.cleanProsePreview
          ? 'text-slate-700'
          : 'italic text-slate-600'}"
      >
        {controller.cleanProsePreview || 'Keep typing to add the observation note…'}
      </p>
    </div>
  {/if}
{/if}

{#if controller.errorMessage}
  <div
    role="alert"
    data-testid="quick-capture-error"
    class="rounded-lg border border-rose-200 bg-rose-50 px-3 py-1.5 text-xs text-rose-700"
  >
    {controller.errorMessage}
  </div>
{/if}
