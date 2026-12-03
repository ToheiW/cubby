<script lang="ts">
  import { untrack } from 'svelte';
  import { Editor } from '@tiptap/core';
  import Placeholder from '@tiptap/extension-placeholder';
  import { Markdown } from '@tiptap/markdown';
  import StarterKit from '@tiptap/starter-kit';
  import { Bold, Heading2, Heading3, Italic, List, ListOrdered } from 'lucide-svelte';

  interface Props {
    documentId: string;
    markdown: string;
    debounceMs?: number;
    placeholder?: string;
    ariaLabel?: string;
    testId?: string;
    onSave: (documentId: string, markdown: string) => void | Promise<unknown>;
  }

  let {
    documentId,
    markdown,
    debounceMs = 400,
    placeholder = 'Write notes… (Markdown shortcuts supported)',
    ariaLabel = 'Notes',
    testId = 'notes-editor',
    onSave,
  }: Props = $props();

  let editorHost: HTMLDivElement | null = $state(null);
  let editor: Editor | null = null;

  // Toolbar active state (reactive for Svelte 5)
  let isH2 = $state(false);
  let isH3 = $state(false);
  let isBold = $state(false);
  let isItalic = $state(false);
  let isBulletList = $state(false);
  let isOrderedList = $state(false);

  // Sync & debounce state (non-reactive internal tracking)
  let syncedDocumentId: string | null = null;
  let lastPersistedMarkdown = '';
  let pendingDocumentId: string | null = null;
  let pendingMarkdown: string | null = null;
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let isApplyingExternalContent = false;

  function readMarkdown(ed: Editor): string {
    if (ed.isEmpty) {
      return '';
    }
    return ed.getMarkdown();
  }

  function refreshToolbarState(ed: Editor) {
    isH2 = ed.isActive('heading', { level: 2 });
    isH3 = ed.isActive('heading', { level: 3 });
    isBold = ed.isActive('bold');
    isItalic = ed.isActive('italic');
    isBulletList = ed.isActive('bulletList');
    isOrderedList = ed.isActive('orderedList');
  }

  function clearDebounceTimer() {
    if (debounceTimer !== null) {
      clearTimeout(debounceTimer);
      debounceTimer = null;
    }
  }

  export function cancelPending() {
    clearDebounceTimer();
    pendingDocumentId = null;
    pendingMarkdown = null;
  }

  export function flush() {
    clearDebounceTimer();
    if (pendingDocumentId === null || pendingMarkdown === null) {
      return;
    }
    const targetDocumentId = pendingDocumentId;
    const targetMarkdown = pendingMarkdown;
    pendingDocumentId = null;
    pendingMarkdown = null;

    if (targetDocumentId === syncedDocumentId) {
      lastPersistedMarkdown = targetMarkdown;
    }
    void onSave(targetDocumentId, targetMarkdown);
  }

  function scheduleSave(nextMarkdown: string) {
    if (syncedDocumentId === null) {
      return;
    }
    if (nextMarkdown === lastPersistedMarkdown && pendingMarkdown === null) {
      return;
    }
    pendingDocumentId = syncedDocumentId;
    pendingMarkdown = nextMarkdown;
    clearDebounceTimer();
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      flush();
    }, debounceMs);
  }

  function applyExternalMarkdown(ed: Editor, nextMarkdown: string) {
    isApplyingExternalContent = true;
    try {
      ed.commands.setContent(nextMarkdown, {
        emitUpdate: false,
        contentType: 'markdown',
      });
      refreshToolbarState(ed);
    } finally {
      isApplyingExternalContent = false;
    }
  }

  // Mount headless TipTap editor once host element is ready
  $effect(() => {
    const host = editorHost;
    if (!host) {
      return;
    }

    const instance = untrack(() => {
      const initialDocumentId = documentId;
      const initialMarkdown = markdown;
      syncedDocumentId = initialDocumentId;
      lastPersistedMarkdown = initialMarkdown;

      return new Editor({
        element: host,
        extensions: [
          StarterKit.configure({
            heading: {
              levels: [1, 2, 3],
            },
          }),
          Placeholder.configure({
            placeholder,
          }),
          Markdown,
        ],
        content: initialMarkdown,
        contentType: 'markdown',
        editorProps: {
          attributes: {
            role: 'textbox',
            'aria-multiline': 'true',
            'aria-label': ariaLabel,
            class:
              'notes-prose min-h-[140px] px-4 py-3 text-sm leading-relaxed text-slate-800 focus:outline-none',
          },
        },
        onCreate: ({ editor: ed }) => {
          refreshToolbarState(ed);
        },
        onSelectionUpdate: ({ editor: ed }) => {
          refreshToolbarState(ed);
        },
        onTransaction: ({ editor: ed }) => {
          refreshToolbarState(ed);
        },
        onUpdate: ({ editor: ed }) => {
          refreshToolbarState(ed);
          if (isApplyingExternalContent) {
            return;
          }
          const nextMarkdown = readMarkdown(ed);
          scheduleSave(nextMarkdown);
        },
        onBlur: () => {
          flush();
        },
      });
    });

    editor = instance;

    return () => {
      flush();
      instance.destroy();
      editor = null;
    };
  });

  // Sync when switching to a different document or receiving external Markdown updates
  $effect(() => {
    const nextDocumentId = documentId;
    const nextMarkdown = markdown;

    if (!editor) {
      return;
    }

    if (nextDocumentId !== syncedDocumentId) {
      // Flush any unsaved edits to the previous document before switching
      flush();
      syncedDocumentId = nextDocumentId;
      lastPersistedMarkdown = nextMarkdown;
      applyExternalMarkdown(editor, nextMarkdown);
      return;
    }

    // Same document: only apply external changes when there is no local pending edit
    if (
      pendingMarkdown === null &&
      nextMarkdown !== lastPersistedMarkdown &&
      nextMarkdown !== readMarkdown(editor)
    ) {
      lastPersistedMarkdown = nextMarkdown;
      applyExternalMarkdown(editor, nextMarkdown);
    }
  });

  function toggleHeading(level: 2 | 3) {
    editor?.chain().focus().toggleHeading({ level }).run();
  }

  function toggleBold() {
    editor?.chain().focus().toggleBold().run();
  }

  function toggleItalic() {
    editor?.chain().focus().toggleItalic().run();
  }

  function toggleBulletList() {
    editor?.chain().focus().toggleBulletList().run();
  }

  function toggleOrderedList() {
    editor?.chain().focus().toggleOrderedList().run();
  }
</script>

<div
  class="rounded-xl border border-slate-200/90 bg-white transition focus-within:border-slate-300 focus-within:ring-2 focus-within:ring-slate-900/5"
>
  <!-- Subtle Notion/Obsidian-style formatting bar -->
  <div
    role="toolbar"
    aria-label="Notes formatting"
    class="flex flex-wrap items-center gap-0.5 rounded-t-xl border-b border-slate-100 bg-slate-50/70 px-2 py-1.5"
  >
    <button
      type="button"
      aria-label="Heading 2"
      aria-pressed={isH2}
      title="Heading 2 (## )"
      onmousedown={(e) => e.preventDefault()}
      onclick={() => toggleHeading(2)}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isH2
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <Heading2 class="h-3.5 w-3.5" />
    </button>

    <button
      type="button"
      aria-label="Heading 3"
      aria-pressed={isH3}
      title="Heading 3 (### )"
      onmousedown={(e) => e.preventDefault()}
      onclick={() => toggleHeading(3)}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isH3
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <Heading3 class="h-3.5 w-3.5" />
    </button>

    <span class="mx-1 h-4 w-px bg-slate-200" aria-hidden="true"></span>

    <button
      type="button"
      aria-label="Bold"
      aria-pressed={isBold}
      title="Bold (**text**)"
      onmousedown={(e) => e.preventDefault()}
      onclick={toggleBold}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isBold
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <Bold class="h-3.5 w-3.5" />
    </button>

    <button
      type="button"
      aria-label="Italic"
      aria-pressed={isItalic}
      title="Italic (*text*)"
      onmousedown={(e) => e.preventDefault()}
      onclick={toggleItalic}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isItalic
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <Italic class="h-3.5 w-3.5" />
    </button>

    <span class="mx-1 h-4 w-px bg-slate-200" aria-hidden="true"></span>

    <button
      type="button"
      aria-label="Bulleted list"
      aria-pressed={isBulletList}
      title="Bulleted list (- )"
      onmousedown={(e) => e.preventDefault()}
      onclick={toggleBulletList}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isBulletList
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <List class="h-3.5 w-3.5" />
    </button>

    <button
      type="button"
      aria-label="Numbered list"
      aria-pressed={isOrderedList}
      title="Numbered list (1. )"
      onmousedown={(e) => e.preventDefault()}
      onclick={toggleOrderedList}
      class="inline-flex h-7 w-7 items-center justify-center rounded-md transition {isOrderedList
        ? 'bg-slate-200/90 text-slate-900'
        : 'text-slate-500 hover:bg-slate-200/60 hover:text-slate-900'}"
    >
      <ListOrdered class="h-3.5 w-3.5" />
    </button>
  </div>

  <!-- Headless TipTap ProseMirror mount point -->
  <div bind:this={editorHost} data-testid={testId}></div>
</div>

<style>
  :global(.notes-prose h1) {
    font-size: 1.25rem;
    font-weight: 700;
    line-height: 1.4;
    color: #0f172a;
    margin-top: 0.75rem;
    margin-bottom: 0.375rem;
  }

  :global(.notes-prose h2) {
    font-size: 1.0625rem;
    font-weight: 650;
    line-height: 1.4;
    color: #0f172a;
    margin-top: 0.75rem;
    margin-bottom: 0.25rem;
  }

  :global(.notes-prose h3) {
    font-size: 0.9375rem;
    font-weight: 600;
    line-height: 1.4;
    color: #1e293b;
    margin-top: 0.625rem;
    margin-bottom: 0.25rem;
  }

  :global(.notes-prose > :first-child) {
    margin-top: 0;
  }

  :global(.notes-prose p) {
    margin-top: 0.25rem;
    margin-bottom: 0.375rem;
  }

  :global(.notes-prose ul) {
    list-style-type: disc;
    padding-left: 1.375rem;
    margin-top: 0.25rem;
    margin-bottom: 0.5rem;
  }

  :global(.notes-prose ol) {
    list-style-type: decimal;
    padding-left: 1.375rem;
    margin-top: 0.25rem;
    margin-bottom: 0.5rem;
  }

  :global(.notes-prose li) {
    margin-top: 0.125rem;
    margin-bottom: 0.125rem;
  }

  :global(.notes-prose li > p) {
    margin: 0;
  }

  :global(.notes-prose strong) {
    font-weight: 600;
    color: #0f172a;
  }

  :global(.notes-prose em) {
    font-style: italic;
  }

  :global(.notes-prose blockquote) {
    border-left: 3px solid #cbd5e1;
    padding-left: 0.875rem;
    color: #475569;
    margin: 0.5rem 0;
  }

  :global(.notes-prose code) {
    background-color: #f1f5f9;
    color: #0f172a;
    border-radius: 0.25rem;
    padding: 0.125rem 0.3rem;
    font-size: 0.8125rem;
  }

  :global(.notes-prose p.is-editor-empty:first-child::before) {
    content: attr(data-placeholder);
    float: left;
    color: #94a3b8;
    pointer-events: none;
    height: 0;
  }
</style>
