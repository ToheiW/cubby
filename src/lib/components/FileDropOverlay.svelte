<script lang="ts">
  import { Trash2, Upload } from 'lucide-svelte';
  import { useDesktopShell } from '$lib/context/appContext';

  interface Props {
    scopeLabel?: string;
    onDropFiles: (paths: string[], moveOriginals: boolean) => unknown | Promise<unknown>;
    pollIntervalMs?: number;
    allowCommandMove?: boolean;
  }

  let {
    scopeLabel = 'Vault',
    onDropFiles,
    pollIntervalMs = 80,
    allowCommandMove = true,
  }: Props = $props();

  const shell = useDesktopShell();

  let isDragOver = $state(false);
  let isCommandMove = $state(false);

  $effect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    let pollTimer: ReturnType<typeof setInterval> | null = null;

    const stopPolling = () => {
      if (pollTimer !== null) {
        clearInterval(pollTimer);
        pollTimer = null;
      }
    };

    const syncCommandState = async () => {
      try {
        const pressed = await shell.isCommandKeyPressed();
        if (!disposed && isDragOver) {
          isCommandMove = pressed;
        }
      } catch {
        // Ignore transient polling errors
      }
    };

    const startPolling = () => {
      if (!allowCommandMove) {
        isCommandMove = false;
        return;
      }
      void syncCommandState();
      if (pollTimer === null) {
        pollTimer = setInterval(() => {
          void syncCommandState();
        }, pollIntervalMs);
      }
    };

    void shell.onFileDrop((event) => {
      if (disposed) {
        return;
      }
      if (event.type === 'enter' || event.type === 'over') {
        if (event.paths.length > 0) {
          isDragOver = true;
          startPolling();
        }
      } else if (event.type === 'leave') {
        stopPolling();
        isDragOver = false;
        isCommandMove = false;
      } else if (event.type === 'drop') {
        stopPolling();
        isDragOver = false;
        isCommandMove = false;
        if (event.paths.length > 0) {
          void (async () => {
            let moveOriginals = false;
            if (allowCommandMove) {
              try {
                moveOriginals = await shell.isCommandKeyPressed();
              } catch {
                moveOriginals = false;
              }
            }
            if (!disposed) {
              await onDropFiles(event.paths, moveOriginals);
            }
          })();
        }
      }
    }).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    return () => {
      disposed = true;
      stopPolling();
      isDragOver = false;
      isCommandMove = false;
      if (unlisten) {
        unlisten();
      }
    };
  });
</script>

{#if isDragOver}
  <div
    data-testid="file-drop-overlay"
    data-mode={isCommandMove ? 'move' : 'copy'}
    class="lv-backdrop-enter pointer-events-none fixed inset-0 z-50 flex items-center justify-center p-6 backdrop-blur-xs {isCommandMove
      ? 'bg-amber-950/35'
      : 'bg-slate-900/30'}"
  >
    <div
      class="lv-drop-card-enter flex max-w-lg flex-col items-center rounded-2xl border-2 border-dashed px-8 py-8 text-center shadow-2xl {isCommandMove
        ? 'border-amber-400 bg-amber-50 text-amber-950'
        : 'border-emerald-400 bg-white text-slate-900'}"
    >
      <div
        class="mb-4 flex h-14 w-14 items-center justify-center rounded-2xl {isCommandMove
          ? 'bg-amber-500 text-white'
          : 'bg-emerald-700 text-white'}"
      >
        {#if isCommandMove}
          <Trash2 class="h-7 w-7" />
        {:else}
          <Upload class="h-7 w-7" />
        {/if}
      </div>

      {#if isCommandMove}
        <p class="text-base font-bold text-amber-950">
          ⌘ Held — Drop to move into Vault (originals will be moved to macOS Trash)
        </p>
        <p class="mt-2 text-xs text-amber-800">
          Files will be copied and verified inside {scopeLabel} first, then verified originals will be
          moved to macOS Trash.
        </p>
      {:else}
        <p class="text-base font-bold text-slate-900">
          Drop to copy into {allowCommandMove ? 'Vault' : scopeLabel}
        </p>
        <p class="mt-2 text-xs text-slate-500">
          {#if allowCommandMove}
            Adding to {scopeLabel}. Hold <kbd class="rounded border border-slate-300 bg-slate-100 px-1.5 py-0.5 font-sans text-[11px] font-semibold text-slate-700">⌘</kbd> to move originals to macOS Trash instead.
          {:else}
            Files and nested folders will be copied non-destructively into your Vault's Inbox.
          {/if}
        </p>
      {/if}
    </div>
  </div>
{/if}
