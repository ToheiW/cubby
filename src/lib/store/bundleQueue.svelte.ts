import type { VaultClient } from '$lib/adapter/vaultClient';
import { formatError, reorderByIds } from '$lib/store/storeUtils';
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

export interface BundleQueueDeps {
  vault: VaultClient;
  syncSnapshot: () => Promise<void>;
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

  getSnapshotInputIds(): string[] {
    return [...this.lessonIds];
  }

  applySnapshot(
    requestedIds: readonly string[],
    items: LessonSummary[],
    estimate: BundleSizeEstimate
  ): void {
    if (this.items.length === 0) {
      this.estimate = emptyBundleEstimate();
      this.isEstimating = false;
      return;
    }

    const refreshedById = new Map(items.map((item) => [item.id, item]));
    const deletedRequestedIds = new Set(
      requestedIds.filter((id) => !refreshedById.has(id))
    );
    const nextItems = this.items
      .filter((item) => !deletedRequestedIds.has(item.id))
      .map((item) => refreshedById.get(item.id) ?? item);
    this.items = nextItems;

    if (nextItems.length === 0) {
      this.estimate = emptyBundleEstimate();
      this.isEstimating = false;
    } else {
      this.estimate = estimate;
      this.isEstimating = false;
    }
  }

  reset(): void {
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

  private async syncMembershipEstimate(): Promise<void> {
    if (this.items.length === 0) {
      this.estimate = emptyBundleEstimate();
      this.isEstimating = false;
      return;
    }

    const generation = this.deps.getVaultGeneration();
    this.isEstimating = true;
    try {
      await this.deps.syncSnapshot();
    } catch (err) {
      if (generation === this.deps.getVaultGeneration() && this.items.length > 0) {
        this.exportError = formatError(err);
        this.isEstimating = false;
      }
    }
  }

  async toggleLesson(lesson: LessonSummary): Promise<void> {
    this.exportError = null;
    this.lastExport = null;
    const exists = this.items.some((item) => item.id === lesson.id);
    if (exists) {
      this.items = this.items.filter((item) => item.id !== lesson.id);
    } else {
      this.items = [...this.items, { ...lesson }];
    }
    await this.syncMembershipEstimate();
  }

  async removeLesson(lessonId: string): Promise<void> {
    this.exportError = null;
    this.lastExport = null;
    if (!this.items.some((item) => item.id === lessonId)) {
      return;
    }
    this.items = this.items.filter((item) => item.id !== lessonId);
    await this.syncMembershipEstimate();
  }

  reorder(orderedIds: string[]): void {
    this.items = reorderByIds(this.items, orderedIds);
  }

  clear(): void {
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
