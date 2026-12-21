import { getContext, setContext } from 'svelte';
import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { ImageThumbnailCache } from '$lib/images/imageThumbnailCache.svelte';
import type { OfficeThumbnailCache } from '$lib/office/officeThumbnailCache.svelte';
import type { PdfRenderer } from '$lib/pdf/pdfRenderer';
import type { AssetImport } from '$lib/store/assetImport.svelte';
import type { AssetInspector } from '$lib/store/assetInspector.svelte';
import type { AssetReplacement } from '$lib/store/assetReplacement.svelte';
import type { AssetSelection } from '$lib/store/assetSelection.svelte';
import type { BundleQueue } from '$lib/store/bundleQueue.svelte';
import type { CalendarStore } from '$lib/store/calendar.svelte';
import type { ClassroomStore } from '$lib/store/classroom.svelte';
import type { InboxStore } from '$lib/store/inbox.svelte';
import type { LessonEditor } from '$lib/store/lessonEditor.svelte';
import type { Sharing } from '$lib/store/sharing.svelte';
import type { TimetableStore } from '$lib/store/timetable.svelte';
import type { VaultStore } from '$lib/store/vaultStore.svelte';

export interface AppContext {
  readonly store: VaultStore;
  readonly shell: DesktopShellAdapter;
  readonly pdf: PdfRenderer;
  readonly officeThumbnails: OfficeThumbnailCache;
  readonly imageThumbnails: ImageThumbnailCache;
}

const APP_CONTEXT_KEY = Symbol('lesson-vault:app-context');

export function setAppContext(context: AppContext): AppContext {
  return setContext(APP_CONTEXT_KEY, context);
}

function requireAppContext(hookName: string): AppContext {
  const context = getContext<AppContext | undefined>(APP_CONTEXT_KEY);
  if (!context) {
    throw new Error(`${hookName}() must be called inside a component mounted under <App>.`);
  }
  return context;
}

export function useVaultStore(): VaultStore {
  return requireAppContext('useVaultStore').store;
}

export function useBundleQueue(): BundleQueue {
  return requireAppContext('useBundleQueue').store.bundle;
}

export function useAssetInspector(): AssetInspector {
  return requireAppContext('useAssetInspector').store.inspector;
}

export function useAssetSelection(): AssetSelection {
  return requireAppContext('useAssetSelection').store.assetSelection;
}

export function useAssetImport(): AssetImport {
  return requireAppContext('useAssetImport').store.import;
}

export function useAssetReplacement(): AssetReplacement {
  return requireAppContext('useAssetReplacement').store.replacement;
}

export function useInboxStore(): InboxStore {
  return requireAppContext('useInboxStore').store.inbox;
}

export function useLessonEditor(): LessonEditor {
  return requireAppContext('useLessonEditor').store.lessonEditor;
}

export function useSharing(): Sharing {
  return requireAppContext('useSharing').store.sharing;
}

export function useTimetableStore(): TimetableStore {
  return requireAppContext('useTimetableStore').store.timetable;
}

export function useCalendarStore(): CalendarStore {
  return requireAppContext('useCalendarStore').store.calendar;
}

export function useClassroomStore(): ClassroomStore {
  return requireAppContext('useClassroomStore').store.classroom;
}

export function useDesktopShell(): DesktopShellAdapter {
  return requireAppContext('useDesktopShell').shell;
}

export function usePdfRenderer(): PdfRenderer {
  return requireAppContext('usePdfRenderer').pdf;
}

export function useOfficeThumbnailCache(): OfficeThumbnailCache {
  return requireAppContext('useOfficeThumbnailCache').officeThumbnails;
}

export function useImageThumbnailCache(): ImageThumbnailCache {
  return requireAppContext('useImageThumbnailCache').imageThumbnails;
}
