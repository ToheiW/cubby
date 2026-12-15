import { getContext, setContext } from 'svelte';
import type {
  ColorMode,
  DuplexMode,
  PaperSize,
  PaperSource,
  ResolvePrintBatchInput,
  ScalingMode,
  Theme,
} from '$lib/types';

export interface NewTextAssetContext {
  themeIds: string[];
  tagNames: string[];
  lessonId: string | null;
  lessonTitle: string | null;
  groupId?: string | null;
  groupTitle?: string | null;
}

export interface PrintProfileDraftSeed {
  name?: string;
  paperSize: PaperSize;
  paperSource: PaperSource;
  copies: number;
  colorMode: ColorMode;
  duplexMode: DuplexMode;
  scalingMode: ScalingMode;
}

export interface OpenSettingsOptions {
  initialProfileDraft?: PrintProfileDraftSeed | null;
}

export interface OpenQuickCaptureOptions {
  initialText?: string;
  initialMode?: 'observation' | 'unsorted';
}

export interface OpenLegacyImportOptions {
  initialTargetClassId?: string | null;
}

export interface ShellModals {
  openCreateTheme(): void;
  openEditTheme(theme: Theme): void;
  openNewTextAsset(context: NewTextAssetContext): void;
  openSettings(
  openSettings(
    initialTab?: 'printProfiles' | 'printers' | 'iphoneSync' | 'classroom' | 'classroomStorage',
    options?: OpenSettingsOptions
  ): void;
  openPrintBatch(input: ResolvePrintBatchInput): void;
  openCommandPalette(mode?: 'search' | 'command'): void;
  openQuickCapture(options?: OpenQuickCaptureOptions): void;
  openLegacyImport(options?: OpenLegacyImportOptions): void;
}

const SHELL_MODALS_KEY = Symbol('lesson-vault:shell-modals');

export function setShellModals(modals: ShellModals): ShellModals {
  return setContext(SHELL_MODALS_KEY, modals);
}

export function useShellModals(): ShellModals {
  const modals = getContext<ShellModals | undefined>(SHELL_MODALS_KEY);
  if (!modals) {
    throw new Error('useShellModals() must be called inside a component mounted under <AppShell>.');
  }
  return modals;
}

export function tryUseShellModals(): ShellModals | undefined {
  return getContext<ShellModals | undefined>(SHELL_MODALS_KEY);
}
