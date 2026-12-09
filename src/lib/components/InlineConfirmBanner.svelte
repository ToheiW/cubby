<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    tone: 'warning' | 'danger';
    ariaLabel: string;
    testId?: string;
    title?: string;
    cancelLabel?: string;
    confirmLabel: string;
    busyLabel?: string;
    isBusy?: boolean;
    error?: string | null;
    errorTestId?: string;
    onDismissError?: () => void;
    onCancel: () => void;
    onConfirm: () => void;
    class?: string;
    children: Snippet;
  }

  let {
    tone,
    ariaLabel,
    testId,
    title,
    cancelLabel = 'Cancel',
    confirmLabel,
    busyLabel,
    isBusy = false,
    error = null,
    errorTestId,
    onDismissError,
    onCancel,
    onConfirm,
    class: className = '',
    children,
  }: Props = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let cancelBtnEl = $state<HTMLButtonElement | null>(null);

  export function focusCancel() {
    cancelBtnEl?.focus();
  }

  export function scrollIntoView() {
    containerEl?.scrollIntoView?.({ block: 'nearest' });
  }
</script>

{#if tone === 'warning'}
  <div
    bind:this={containerEl}
    role="alertdialog"
    aria-label={ariaLabel}
    data-testid={testId}
    class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-950 {className}"
  >
    <span>{@render children()}</span>
    <div class="flex items-center gap-2">
      <button
        bind:this={cancelBtnEl}
        type="button"
        disabled={isBusy}
        onclick={onCancel}
        class="lv-press rounded-lg border border-amber-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-800 hover:bg-amber-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {cancelLabel}
      </button>
      <button
        type="button"
        disabled={isBusy}
        onclick={onConfirm}
        class="lv-press rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-semibold text-white hover:bg-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {isBusy && busyLabel ? busyLabel : confirmLabel}
      </button>
    </div>
  </div>
{:else}
  <div
    bind:this={containerEl}
    role="alertdialog"
    aria-label={ariaLabel}
    data-testid={testId}
    class="rounded-xl border border-rose-200 bg-rose-50/80 p-3.5 {className}"
  >
    {#if title}
      <p class="break-words text-xs font-semibold text-rose-950">{title}</p>
    {/if}
    <p class="{title ? 'mt-1' : ''} text-xs text-rose-900">
      {@render children()}
    </p>

    {#if error}
      <div
        role="alert"
        data-testid={errorTestId}
        class="mt-2.5 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-rose-300 bg-white px-3 py-2 text-xs text-rose-900"
      >
        <span>{error}</span>
        <div class="flex items-center gap-2">
          {#if onDismissError}
            <button
              type="button"
              onclick={onDismissError}
              class="rounded px-2 py-0.5 text-xs font-medium text-slate-700 hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1"
            >
              Dismiss
            </button>
          {/if}
          <button
            type="button"
            disabled={isBusy}
            onclick={onConfirm}
            class="rounded bg-rose-600 px-2 py-0.5 text-xs font-semibold text-white hover:bg-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1 disabled:opacity-60"
          >
            Retry
          </button>
        </div>
      </div>
    {/if}

    <div class="mt-3 flex items-center justify-end gap-2">
      <button
        bind:this={cancelBtnEl}
        type="button"
        onclick={onCancel}
        disabled={isBusy}
        class="lv-press rounded-lg border border-rose-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {cancelLabel}
      </button>
      <button
        type="button"
        onclick={onConfirm}
        disabled={isBusy}
        class="lv-press rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-rose-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-1 disabled:opacity-60"
      >
        {isBusy && busyLabel ? busyLabel : confirmLabel}
      </button>
    </div>
  </div>
{/if}
