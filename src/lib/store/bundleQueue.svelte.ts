import type { VaultClient } from '$lib/adapter/vaultClient';
import type {
  BundleExportResult,
  BundleSizeEstimate,
  BundleSizeTier,
  LessonSummary,
} from '$lib/types';

const WECHAT_AMBER_THRESHOLD_BYTES = 100 * 1024 * 1024;
const WECHAT_RED_THRESHOLD_BYTES = 200 * 1024 * 1024;

function emptyBundleEstimate(): BundleSizeEstimate {
  return {
    totalBytes: 0,
    assetCount: 0,
    missingAssets: [],
  };
}

function formatError(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  return 'An unexpected error occurred.';
}

export interface BundleQueueDeps {
  vault: VaultClient;
  hasActiveVault: () => boolean;
  getVaultGeneration: () => number;
}

export class BundleQueue {
  items = $state<LessonSummary[]>([]);
  drawerOpen = $state(false);
  estimate = $state<BundleSizeEstimate>(emptyBundleEstimate());
  isEstimating = $state(false);
  isExporting = $state(false);
  lastExport = $state<BundleExportResult | null>(null);
  exportError = $state<string | null>(null);

  private _version = 0;
  private estimateRequestId = 0;

  lessonIds = $derived(this.items.map((lesson) => lesson.id));

  sizeTier = $derived.by<BundleSizeTier>(() => {
    const bytes = this.estimate.totalBytes;
    if (bytes > WECHAT_RED_THRESHOLD_BYTES) {
      return 'red';
    }
    if (bytes >= WECHAT_AMBER_THRESHOLD_BYTES) {
      return 'amber';
    }
    return 'green';
  });

  constructor(private readonly deps: BundleQueueDeps) {}

  get version(): number {
    return this._version;
  }

  getSnapshotInputIds(): string[] {
    return this.items.map((item) => item.id);
  }

  applySnapshot(
    requestedVersion: number,
    items: LessonSummary[],
    estimate: BundleSizeEstimate,
    requestedIds: readonly string[] = []
  ): void {
    if (this._version === requestedVersion) {
      this.estimateRequestId += 1;
      this.items = items;
      this.estimate = estimate;
      this.isEstimating = false;
      return;
    }

    const refreshedById = new Map(items.map((item) => [item.id, item]));
    const deletedRequestedIds = new Set(
      requestedIds.filter((id) => !refreshedById.has(id))
    );
    this.items = this.items
      .filter((item) => !deletedRequestedIds.has(item.id))
      .map((item) => refreshedById.get(item.id) ?? item);
  }

  reset(): void {
    this.estimateRequestId += 1;
    this._version += 1;
    this.items = [];
    this.drawerOpen = false;
    this.estimate = emptyBundleEstimate();
    this.isEstimating = false;
    this.isExporting = false;
    this.lastExport = null;
    this.exportError = null;
  }

  toggleDrawer(): void {
    this.drawerOpen = !this.drawerOpen;
  }

  setDrawerOpen(open: boolean): void {
    this.drawerOpen = open;
  }

  async refreshEstimate(): Promise<void> {
    const generation = this.deps.getVaultGeneration();
    const requestId = ++this.estimateRequestId;
    if (!this.deps.hasActiveVault() || this.items.length === 0) {
      this.estimate = emptyBundleEstimate();
      this.isEstimating = false;
      return;
    }

    this.isEstimating = true;
    try {
      const estimate = await this.deps.vault.query({
        op: 'estimateBundleSize',
        lessonIds: this.items.map((item) => item.id),
      });
      if (generation === this.deps.getVaultGeneration() && requestId === this.estimateRequestId) {
        this.estimate = estimate;
      }
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && requestId === this.estimateRequestId) {
        this.exportError = formatError(err);
      }
    } finally {
      if (generation === this.deps.getVaultGeneration() && requestId === this.estimateRequestId) {
        this.isEstimating = false;
      }
    }
  }

  async toggleLesson(lesson: LessonSummary): Promise<void> {
    this.exportError = null;
    this.lastExport = null;
    this._version += 1;
    const exists = this.items.some((item) => item.id === lesson.id);
    if (exists) {
      this.items = this.items.filter((item) => item.id !== lesson.id);
    } else {
      this.items = [...this.items, { ...lesson }];
    }
    await this.refreshEstimate();
  }

  async removeLesson(lessonId: string): Promise<void> {
    this.exportError = null;
    this.lastExport = null;
    if (!this.items.some((item) => item.id === lessonId)) {
      return;
    }
    this._version += 1;
    this.items = this.items.filter((item) => item.id !== lessonId);
    await this.refreshEstimate();
  }

  reorder(orderedIds: string[]): void {
    this._version += 1;
    const byId = new Map(this.items.map((item) => [item.id, item]));
    const next: LessonSummary[] = [];
    for (const id of orderedIds) {
      const found = byId.get(id);
      if (found && !next.includes(found)) {
        next.push(found);
      }
    }
    for (const item of this.items) {
      if (!next.includes(item)) {
        next.push(item);
      }
    }
    this.items = next;
  }

  clear(): void {
    this.estimateRequestId += 1;
    this._version += 1;
    this.items = [];
    this.estimate = emptyBundleEstimate();
    this.isEstimating = false;
    this.lastExport = null;
    this.exportError = null;
  }

  async exportZip(): Promise<BundleExportResult | null> {
    if (this.items.length === 0 || this.isExporting) {
      return null;
    }
    const generation = this.deps.getVaultGeneration();
    this.exportError = null;
    this.lastExport = null;
    this.isExporting = true;
    try {
      const result = await this.deps.vault.mutate({
        op: 'exportBundleZip',
        lessonIds: this.items.map((item) => item.id),
      });
      if (generation === this.deps.getVaultGeneration()) {
        this.lastExport = result;
      }
      return result;
    } catch (err) {
      if (generation === this.deps.getVaultGeneration()) {
        this.exportError = formatError(err);
      }
      return null;
    } finally {
      if (generation === this.deps.getVaultGeneration()) {
        this.isExporting = false;
      }
    }
  }

  dismissExportResult(): void {
    this.lastExport = null;
  }

  clearExportError(): void {
    this.exportError = null;
  }
}
