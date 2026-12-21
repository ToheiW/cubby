import path from 'node:path';
import { fireEvent, render, screen, waitFor, within, type RenderResult } from '@testing-library/svelte';
import type { Component } from 'svelte';
import type { Asset, LessonDetail, Theme, VaultInfo } from '$lib/bindings';
import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import type { PdfRenderer } from '$lib/pdf/pdfRenderer';
import { MockDesktopShellAdapter, type MockDesktopShellOptions } from './mockDesktopShell';
import { MockPdfRenderer, type MockPdfRendererOptions } from './mockPdfRenderer';
import {
  getSharedStdioVaultClient,
  type BridgeSessionPaths,
  type StdioVaultClient,
} from './stdioVaultClient';
import {
  withVaultFaults,
  type FaultControllableVaultClient,
  type VaultFaultMap,
} from './vaultFaults';

export interface SeedThemeSpec {
  key?: string;
  name: string;
  icon?: string;
  color?: string;
}

export interface SeedLessonSpec {
  key?: string;
  title: string;
  aimsMarkdown?: string;
  themeKeys?: string[];
  tags?: string[];
  props?: string[];
}

export interface SeedTextAssetSpec {
  key?: string;
  title: string;
  notesMarkdown?: string;
  themeKeys?: string[];
  tagNames?: string[];
  lessonKey?: string;
}

export interface SeedFileAssetSpec {
  key?: string;
  filename: string;
  sizeBytes?: number;
  content?: string;
  title?: string;
  notesMarkdown?: string;
  themeKeys?: string[];
  tagNames?: string[];
  lessonKey?: string;
  lessonKeys?: string[];
  moveOriginals?: boolean;
  missingOnDisk?: boolean;
}

export interface SeedCoverAssetSpec {
  lessonKey: string;
  assetKey: string;
}

export interface TestVaultSeed {
  themes?: SeedThemeSpec[];
  lessons?: SeedLessonSpec[];
  textAssets?: SeedTextAssetSpec[];
  fileAssets?: SeedFileAssetSpec[];
  coverAssets?: SeedCoverAssetSpec[];
}

export interface CreateTestVaultOptions {
  /** Pinned YYYY-MM-DD date used by Bundle ZIP export filenames (e.g. `2026-11-30`). */
  exportDate?: string | null;
  /** Name of the initial Vault directory created inside `vaultsDir` (default: `TestVault`). */
  vaultName?: string;
  /** Whether to create and open an initial Vault (default: `true`). Set `false` for empty startup tests. */
  createVault?: boolean;
  /** Declarative entities seeded via real Rust `VaultClient` calls into `TempDir`. */
  seed?: TestVaultSeed;
  /** Optional initial mutation faults applied via `withVaultFaults`. */
  faults?: VaultFaultMap;
  /** Initial OS mock options for `MockDesktopShellAdapter`. */
  shellOptions?: MockDesktopShellOptions;
  /** Initial mock options for `MockPdfRenderer`. */
  pdfOptions?: MockPdfRendererOptions;
  /** Override the `StdioVaultClient` (defaults to the persistent per-worker bridge). */
  client?: StdioVaultClient;
}

export interface TestVaultContext {
  bridge: StdioVaultClient;
  vault: FaultControllableVaultClient;
  shell: MockDesktopShellAdapter;
  pdf: MockPdfRenderer;
  paths: BridgeSessionPaths;
  vaultInfo: VaultInfo | null;
  themes: Record<string, Theme>;
  lessons: Record<string, LessonDetail>;
  assets: Record<string, Asset>;
  createFixtureFile(
    filename: string,
    options?: { sizeBytes?: number; content?: string }
  ): Promise<string>;
  unlinkAssetFile(asset: Asset): Promise<void>;
  trashedPaths(): Promise<string[]>;
  trashedBatches(): Promise<string[][]>;
}

function resolveThemeIds(
  keys: string[] | undefined,
  themesByKey: Record<string, Theme>
): string[] {
  if (!keys || keys.length === 0) {
    return [];
  }
  return keys.map((key) => {
    const theme = themesByKey[key];
    if (!theme) {
      throw new Error(`Unknown seeded Theme key "${key}"`);
    }
    return theme.id;
  });
}

function resolveLessonId(
  key: string | undefined,
  lessonsByKey: Record<string, LessonDetail>
): string | null {
  if (!key) {
    return null;
  }
  const lesson = lessonsByKey[key];
  if (!lesson) {
    throw new Error(`Unknown seeded Lesson key "${key}"`);
  }
  return lesson.id;
}

/**
 * Declarative real-Rust test harness: resets the persistent `vault_test_bridge` into
 * a fresh `TempDir` + `VaultSession` + `FakeTrashAdapter`, optionally creates a Vault,
 * and seeds Themes, Lessons, Tags, Props, and Assets strictly via real `VaultClient` calls.
 */
export async function createTestVault(
  options: CreateTestVaultOptions = {}
): Promise<TestVaultContext> {
  const bridge = options.client ?? getSharedStdioVaultClient();
  const paths = await bridge.resetSession({ exportDate: options.exportDate ?? null });
  const shell = new MockDesktopShellAdapter({
    syncBridge: bridge,
    ...options.shellOptions,
  });
  const pdf = new MockPdfRenderer(options.pdfOptions);
  const shouldCreateVault = options.createVault ?? true;

  let vaultInfo: VaultInfo | null = null;
  if (shouldCreateVault) {
    const vaultPath = path.join(paths.vaultsDir, options.vaultName ?? 'TestVault');
    vaultInfo = await bridge.session({ op: 'createVault', path: vaultPath });
  }

  const themes: Record<string, Theme> = {};
  const lessons: Record<string, LessonDetail> = {};
  const assets: Record<string, Asset> = {};

  const seed = options.seed;
  if (seed) {
    if (!vaultInfo) {
      throw new Error('Cannot seed entities when createVault is false.');
    }

    for (const spec of seed.themes ?? []) {
      const created = await bridge.mutate({
        op: 'createTheme',
        input: {
          name: spec.name,
          icon: spec.icon,
          color: spec.color,
        },
      });
      themes[spec.key ?? spec.name] = created;
    }

    for (const spec of seed.lessons ?? []) {
      let detail = await bridge.mutate({
        op: 'createLesson',
        input: {
          title: spec.title,
          themeIds: resolveThemeIds(spec.themeKeys, themes),
        },
      });
      if (spec.aimsMarkdown !== undefined) {
        detail = await bridge.mutate({
          op: 'updateLesson',
          input: { id: detail.id, aimsMarkdown: spec.aimsMarkdown },
        });
      }
      for (const tagName of spec.tags ?? []) {
        detail = await bridge.mutate({
          op: 'attachTagToLesson',
          lessonId: detail.id,
          name: tagName,
        });
      }
      for (const propLabel of spec.props ?? []) {
        await bridge.mutate({
          op: 'addProp',
          lessonId: detail.id,
          label: propLabel,
        });
      }
      lessons[spec.key ?? spec.title] = detail;
    }

    for (const spec of seed.textAssets ?? []) {
      const created = await bridge.mutate({
        op: 'createTextAsset',
        input: {
          title: spec.title,
          notesMarkdown: spec.notesMarkdown ?? '',
          themeIds: spec.themeKeys ? resolveThemeIds(spec.themeKeys, themes) : undefined,
          tagNames: spec.tagNames ?? [],
          lessonId: resolveLessonId(spec.lessonKey, lessons),
        },
      });
      assets[spec.key ?? spec.title] = created;
    }

    let seedFileIndex = 0;
    for (const spec of seed.fileAssets ?? []) {
      const fixtureRelPath = path.join(`seed-${seedFileIndex++}`, spec.filename);
      const sparse = await bridge.createSparseFile({
        path: fixtureRelPath,
        sizeBytes: spec.sizeBytes ?? (spec.content === undefined ? 64 : 0),
        content: spec.content,
      });

      const lessonKeys = [
        ...(spec.lessonKey ? [spec.lessonKey] : []),
        ...(spec.lessonKeys ?? []),
      ];
      const primaryLessonId = resolveLessonId(lessonKeys[0], lessons);

      const imported = await bridge.mutate({
        op: 'importFileAssets',
        input: {
          sourcePaths: [sparse.path],
          themeIds: resolveThemeIds(spec.themeKeys, themes),
          tagNames: spec.tagNames ?? [],
          lessonId: primaryLessonId,
          moveOriginals: spec.moveOriginals ?? false,
        },
      });

      let asset = imported.assets[0];
      if (spec.title !== undefined || spec.notesMarkdown !== undefined) {
        asset = await bridge.mutate({
          op: 'updateAsset',
          input: {
            id: asset.id,
            title: spec.title ?? null,
            notesMarkdown: spec.notesMarkdown ?? null,
          },
        });
      }

      for (const extraLessonKey of lessonKeys.slice(1)) {
        const extraLessonId = resolveLessonId(extraLessonKey, lessons);
        if (extraLessonId) {
          await bridge.mutate({
            op: 'linkAssetsToLesson',
            lessonId: extraLessonId,
            assetIds: [asset.id],
          });
        }
      }

      if (spec.missingOnDisk && asset.relativePath) {
        await bridge.unlinkVaultFile(path.join(vaultInfo.path, asset.relativePath));
      }

      assets[spec.key ?? spec.title ?? spec.filename] = asset;
    }

    for (const spec of seed.coverAssets ?? []) {
      const lessonId = resolveLessonId(spec.lessonKey, lessons);
      const asset = assets[spec.assetKey];
      if (!lessonId) {
        throw new Error(`Unknown seeded Lesson key "${spec.lessonKey}"`);
      }
      if (!asset) {
        throw new Error(`Unknown seeded Asset key "${spec.assetKey}"`);
      }
      await bridge.mutate({
        op: 'setLessonCoverAsset',
        lessonId,
        assetId: asset.id,
      });
    }

    // Re-hydrate seeded Lessons and Assets so handles reflect final links, covers, and isMissing state
    for (const key of Object.keys(lessons)) {
      const snap = await bridge.query({
        op: 'getVaultSnapshot',
        input: { activeLessonId: lessons[key].id },
      });
      if (snap.activeLesson) {
        lessons[key] = snap.activeLesson;
      }
    }
    if (Object.keys(assets).length > 0) {
      const { assets: allAssets } = await bridge.query({ op: 'getVaultSnapshot' });
      const byId = new Map(allAssets.map((a) => [a.id, a]));
      for (const key of Object.keys(assets)) {
        const refreshed = byId.get(assets[key].id);
        if (refreshed) {
          assets[key] = refreshed;
        }
      }
    }
  }

  // Wrap with fault injector AFTER seeding so initial faults apply strictly to test actions
  const vault = withVaultFaults(bridge, options.faults);

  return {
    bridge,
    vault,
    shell,
    pdf,
    paths,
    vaultInfo,
    themes,
    lessons,
    assets,
    async createFixtureFile(
      filename: string,
      fileOptions: { sizeBytes?: number; content?: string } = {}
    ): Promise<string> {
      const created = await bridge.createSparseFile({
        path: filename,
        sizeBytes: fileOptions.sizeBytes ?? (fileOptions.content === undefined ? 64 : 0),
        content: fileOptions.content,
      });
      return created.path;
    },
    async unlinkAssetFile(asset: Asset): Promise<void> {
      if (!vaultInfo) {
        throw new Error('Cannot unlink Asset file without an active Vault.');
      }
      if (!asset.relativePath) {
        throw new Error(`Asset "${asset.id}" is not file-backed.`);
      }
      await bridge.unlinkVaultFile(path.join(vaultInfo.path, asset.relativePath));
    },
    trashedPaths(): Promise<string[]> {
      return bridge.trashedPaths();
    },
    trashedBatches(): Promise<string[][]> {
      return bridge.trashedBatches();
    },
  };
}

export interface AppSeamProps {
  vault?: VaultClient;
  shell?: DesktopShellAdapter;
  pdf?: PdfRenderer;
}

export interface RenderedTestApp extends TestVaultContext {
  view: RenderResult<Component<AppSeamProps>>;
}

/**
 * Seeds a real Rust Vault in `TempDir` and mounts a Svelte root component receiving
 * `{ vault, shell, pdf }` over the `VaultClient`, `DesktopShellAdapter`, and `PdfRenderer` seams.
 */
export async function renderApp(
  component: Component<AppSeamProps>,
  options: CreateTestVaultOptions = {}
): Promise<RenderedTestApp> {
  const ctx = await createTestVault(options);
  const view = render(component, {
    props: {
      vault: ctx.vault,
      shell: ctx.shell,
      pdf: ctx.pdf,
    },
  });
  return { ...ctx, view };
}

/**
 * Navigates from Cubby's default Timetable launch view to the Library "All" view.
 */
export async function openLibraryAll(): Promise<void> {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  await fireEvent.click(within(nav).getByRole('button', { name: /^all$/i }));
  await screen.findByRole('tablist', { name: /vault view/i });
}

/**
 * Mounts `<App />` via `renderApp` and navigates to the Library "All" view for Library/Asset/Lesson tests.
 */
export async function renderLibraryApp(
  component: Component<AppSeamProps>,
  options: CreateTestVaultOptions = {}
): Promise<RenderedTestApp> {
  const ctx = await renderApp(component, options);
  await openLibraryAll();
  return ctx;
}

/**
 * Navigates to Timetable (refreshing snapshot for any post-mount seed writes) and switches to Week View.
 */
export async function openTimetableWeek(): Promise<void> {
  const nav = await screen.findByRole('navigation', { name: /vault navigation/i });
  const revBefore =
    screen.queryByTestId('timetable-workspace')?.getAttribute('data-snapshot-revision') ?? '0';
  const timetableBtn = within(nav).getByRole('button', { name: /^timetable$/i });
  await fireEvent.click(timetableBtn);
  const weekTab = await screen.findByRole('tab', { name: /^week$/i });
  if (weekTab.getAttribute('aria-selected') !== 'true') {
    await fireEvent.click(weekTab);
  }
  await waitFor(() => {
    const workspace = screen.queryByTestId('timetable-workspace');
    const revAfter = workspace?.getAttribute('data-snapshot-revision') ?? '0';
    if (
      screen.queryByTestId('timetable-skeleton') !== null ||
      revAfter === '0' ||
      revAfter === revBefore
    ) {
      throw new Error('Waiting for fresh Timetable Week snapshot');
    }
  });
}
