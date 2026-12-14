import { untrack } from 'svelte';
import type { AssetKind } from '$lib/types';

export type RecentItemKind =
  | 'lesson'
  | 'asset'
  | 'assetGroup'
  | 'theme'
  | 'tag'
  | 'calendarEvent'
  | 'calendarTodo'
  | 'inboxItem'
  | 'timetableWeek'
  | 'student'
  | 'observation';

export interface RecentPaletteItem {
  key: string;
  kind: RecentItemKind;
  id: string;
  title: string;
  subtitle?: string | null;
  classId?: string | null;
  assetKind?: AssetKind | null;
  hasFile?: boolean;
  color?: string | null;
  completed?: boolean;
}

export const MAX_RECENT_PALETTE_ITEMS = 8;

/**
 * Session-only, in-memory per-Vault recently opened items tracker.
 * Automatically clears when the active Vault changes (zero SQLite schema impact).
 */
export class SessionRecentsStore {
  private boundVaultPath = $state<string | null>(null);
  items = $state<RecentPaletteItem[]>([]);

  bindVault(vaultPath: string | null): void {
    const currentPath = untrack(() => this.boundVaultPath);
    if (currentPath !== vaultPath) {
      this.boundVaultPath = vaultPath;
      this.items = [];
    }
  }

  record(item: RecentPaletteItem): void {
    const current = untrack(() => this.items);
    const existingHead = current[0];
    if (
      existingHead &&
      existingHead.key === item.key &&
      existingHead.title === item.title &&
      existingHead.subtitle === item.subtitle
    ) {
      return;
    }
    const next = [item, ...current.filter((existing) => existing.key !== item.key)];
    this.items = next.slice(0, MAX_RECENT_PALETTE_ITEMS);
  }

  remove(key: string): void {
    const current = untrack(() => this.items);
    this.items = current.filter((item) => item.key !== key);
  }

  clear(): void {
    this.items = [];
  }
}

export function createSessionRecentsStore(): SessionRecentsStore {
  return new SessionRecentsStore();
}
