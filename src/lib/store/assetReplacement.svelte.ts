import type { DesktopShellAdapter } from '$lib/adapter/desktopShell';
import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError } from '$lib/store/storeUtils';
import type {
  AssetReplacementPreflight,
  AssetReplacementSourceInput,
  InspectAssetReplacementInput,
  ReplaceAssetFileInput,
  ReplaceAssetFileResult,
} from '$lib/types';
import { formatReplacementSuccessToast } from '$lib/utils/assetReplacementDisplay';

export interface PendingAssetReplacement {
  assetId: string;
  source: AssetReplacementSourceInput;
  preflight: AssetReplacementPreflight;
  contextLessonId: string | null;
  resetPrepProgress: boolean;
}

export interface ReplacementToast {
  id: number;
  tone: 'success' | 'info' | 'error';
  title: string;
  detail: string | null;
}

export interface AssetReplacementDependencies {
  vault: VaultClient;
  shell: DesktopShellAdapter;
  getVaultGeneration: () => number;
  syncSnapshot: (options?: { replacedAssetId?: string }) => Promise<void>;
  setError: (message: string | null) => void;
  onInboxItemConsumed: (relativePath: string) => void;
}

export class AssetReplacement {
  pending = $state<PendingAssetReplacement | null>(null);
  isInspecting = $state(false);
  isReplacing = $state(false);
  errorMessage = $state<string | null>(null);
  toast = $state<ReplacementToast | null>(null);

  private inspectSeq = 0;
  private toastSeq = 0;
  private toastTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(private readonly deps: AssetReplacementDependencies) {}

  reset(): void {
    this.inspectSeq += 1;
    this.pending = null;
    this.isInspecting = false;
    this.isReplacing = false;
    this.errorMessage = null;
    this.dismissToast();
  }

  dismissToast(): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    this.toast = null;
  }

  private showToast(
    tone: ReplacementToast['tone'],
    title: string,
    detail: string | null
  ): void {
    if (this.toastTimer !== null) {
      clearTimeout(this.toastTimer);
      this.toastTimer = null;
    }
    const id = ++this.toastSeq;
    this.toast = { id, tone, title, detail };
    const durationMs = tone === 'error' ? 5000 : 4200;
    this.toastTimer = setTimeout(() => {
      if (this.toast?.id === id) {
        this.toast = null;
      }
      this.toastTimer = null;
    }, durationMs);
  }

  async inspect(input: InspectAssetReplacementInput): Promise<AssetReplacementPreflight> {
    return await this.deps.vault.query({
      op: 'inspectAssetReplacement',
      input,
    });
  }

  async replace(input: ReplaceAssetFileInput): Promise<ReplaceAssetFileResult> {
    const result = await this.deps.vault.mutate({
      op: 'replaceAssetFile',
      input,
    });
    if (!result.unchanged) {
      if (input.source.kind === 'inboxRelativePath') {
        this.deps.onInboxItemConsumed(input.source.relativePath);
      }
      await this.deps.syncSnapshot({ replacedAssetId: result.asset.id });
    }
    return result;
  }

  async pickAndInspectForAsset(
    assetId: string,
    options: { contextLessonId?: string | null } = {}
  ): Promise<AssetReplacementPreflight | null> {
    if (this.isInspecting || this.isReplacing) {
      return null;
    }
    const startGen = this.deps.getVaultGeneration();
    this.deps.setError(null);
    try {
      const selectedPaths = await this.deps.shell.pickFiles({
        title: 'Choose replacement file',
        multiple: false,
      });
      if (startGen !== this.deps.getVaultGeneration() || selectedPaths.length === 0) {
        return null;
      }
      return await this.beginReplacement({
        assetId,
        source: { kind: 'externalPath', path: selectedPaths[0] },
        contextLessonId: options.contextLessonId ?? null,
      });
    } catch (err) {
      if (startGen === this.deps.getVaultGeneration()) {
        this.deps.setError(formatError(err));
      }
      return null;
    }
  }

  async beginReplacement(options: {
    assetId: string;
    source: AssetReplacementSourceInput;
    contextLessonId?: string | null;
  }): Promise<AssetReplacementPreflight | null> {
    if (this.isReplacing) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    const seq = ++this.inspectSeq;
    this.deps.setError(null);
    this.errorMessage = null;
    this.isInspecting = true;

    try {
      const preflight = await this.inspect({
        assetId: options.assetId,
        source: options.source,
      });
      if (generation !== this.deps.getVaultGeneration() || seq !== this.inspectSeq) {
        return null;
      }
      this.pending = {
        assetId: options.assetId,
        source: options.source,
        preflight,
        contextLessonId: options.contextLessonId ?? null,
        resetPrepProgress: true,
      };
      return preflight;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && seq === this.inspectSeq) {
        this.deps.setError(formatError(err));
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration() && seq === this.inspectSeq) {
        this.isInspecting = false;
      }
    }
  }

  setResetPrepProgress(checked: boolean): void {
    const current = this.pending;
    if (!current || this.isReplacing) {
      return;
    }
    this.pending = {
      ...current,
      resetPrepProgress: checked,
    };
  }

  cancel(): void {
    if (this.isReplacing) {
      return;
    }
    this.inspectSeq += 1;
    this.pending = null;
    this.errorMessage = null;
  }

  async commitReplacement(): Promise<ReplaceAssetFileResult | null> {
    const current = this.pending;
    if (!current || this.isReplacing || current.preflight.isIdenticalToCurrent) {
      return null;
    }

    const generation = this.deps.getVaultGeneration();
    this.errorMessage = null;
    this.isReplacing = true;

    try {
      const result = await this.replace({
        assetId: current.assetId,
        source: current.source,
        resetPrepProgress: current.resetPrepProgress,
      });

      if (generation !== this.deps.getVaultGeneration()) {
        return result;
      }

      this.pending = null;
      const toastCopy = formatReplacementSuccessToast(result, current.source);
      this.showToast(result.unchanged ? 'info' : 'success', toastCopy.title, toastCopy.detail);
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.errorMessage = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isReplacing = false;
      }
    }
  }
}
