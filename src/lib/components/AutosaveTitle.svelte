<script lang="ts">
  import { untrack } from 'svelte';

  interface Props {
    documentId: string;
    title: string;
    ariaLabel: string;
    placeholder?: string;
    debounceMs?: number;
    class?: string;
    onSave: (
      documentId: string,
      nextTitle: string
    ) => Promise<string | null | void> | string | null | void;
  }

  let {
    documentId,
    title,
    ariaLabel,
    placeholder = '',
    debounceMs = 350,
    class: className = '',
    onSave,
  }: Props = $props();

  let draftTitle = $state(untrack(() => title));
  let inputEl: HTMLInputElement | null = $state(null);

  export function focus(select = true) {
    inputEl?.focus();
    if (select) {
      inputEl?.select();
    }
  }

  // Sync & debounce state (non-reactive internal tracking)
  let lastSyncedDocumentId: string | null = null;
  let lastPersistedTitle = '';
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let pending: { documentId: string; title: string } | null = null;

  function clearPendingTimer() {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  export function cancelPending() {
    clearPendingTimer();
    pending = null;
  }

  export function flush() {
    clearPendingTimer();
    if (pending === null) {
      return;
    }
    const { documentId: targetDocumentId, title: targetTitle } = pending;
    pending = null;
    void persistTitle(targetDocumentId, targetTitle);
  }

  async function persistTitle(targetDocumentId: string, nextTitle: string) {
    if (
      targetDocumentId === lastSyncedDocumentId &&
      nextTitle.trim() === lastPersistedTitle.trim() &&
      nextTitle.trim().length > 0
    ) {
      return;
    }
    const persisted = await onSave(targetDocumentId, nextTitle);
    if (typeof persisted === 'string' && targetDocumentId === lastSyncedDocumentId) {
      lastPersistedTitle = persisted;
    }
  }

  function handleInput(event: Event) {
    const value = (event.currentTarget as HTMLInputElement).value;
    draftTitle = value;
    pending = { documentId, title: value };
    clearPendingTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      flush();
    }, debounceMs);
  }

  function handleBlur() {
    flush();
  }

  // Keep draftTitle synced when switching documents or receiving external title updates
  $effect(() => {
    const nextDocumentId = documentId;
    const nextTitle = title;

    if (nextDocumentId !== lastSyncedDocumentId) {
      flush();
      lastSyncedDocumentId = nextDocumentId;
      draftTitle = nextTitle;
      lastPersistedTitle = nextTitle;
    } else if (nextTitle !== lastPersistedTitle && pending === null) {
      draftTitle = nextTitle;
      lastPersistedTitle = nextTitle;
    }
  });

  // Flush any pending title edit on unmount (unless cancelled via cancelPending)
  $effect(() => {
    return () => {
      flush();
    };
  });
</script>

<input
  bind:this={inputEl}
  type="text"
  aria-label={ariaLabel}
  value={draftTitle}
  oninput={handleInput}
  onblur={handleBlur}
  {placeholder}
  class={className}
/>
