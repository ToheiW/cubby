// TEMPORARY SHIM — delete in Ticket 07 once `vaultStore.test.ts` (Ticket 05) and
// `App.test.ts` (Ticket 06) finish migrating off legacy `VaultAdapter` onto `{ vault, shell }`.

import type {
  Asset,
  VaultMutation,
  VaultQuery,
  VaultSessionCmd,
} from '$lib/bindings';
import type { DesktopShellAdapter } from './desktopShell';
import type { VaultAdapter } from './vaultAdapter';
import type {
  VaultClient,
  VaultMutationData,
  VaultQueryData,
  VaultSessionData,
} from './vaultClient';

function assertNever(value: never): never {
  throw new Error(`Unhandled Vault operation in temporary shim: ${JSON.stringify(value)}`);
}

// TEMPORARY SHIM — delete in Ticket 07
export function isLegacyVaultAdapter(value: unknown): value is VaultAdapter {
  return (
    typeof value === 'object' &&
    value !== null &&
    'getStartupVaultState' in value &&
    typeof (value as { getStartupVaultState?: unknown }).getStartupVaultState === 'function'
  );
}

// TEMPORARY SHIM — delete in Ticket 07
export function adaptLegacyVaultAdapter(adapter: VaultAdapter): {
  vault: VaultClient;
  shell: DesktopShellAdapter;
} {
  const vault: VaultClient = {
    async session<C extends VaultSessionCmd>(cmd: C): Promise<VaultSessionData<C['op']>> {
      switch (cmd.op) {
        case 'startup':
          return (await adapter.getStartupVaultState()) as VaultSessionData<C['op']>;
        case 'createVault':
          return (await adapter.createVault(cmd.path)) as VaultSessionData<C['op']>;
        case 'openVault':
          return (await adapter.openVault(cmd.path)) as VaultSessionData<C['op']>;
        default:
          return assertNever(cmd);
      }
    },

    async query<Q extends VaultQuery>(query: Q): Promise<VaultQueryData<Q['op']>> {
      switch (query.op) {
        case 'listThemes':
          return (await adapter.listThemes()) as VaultQueryData<Q['op']>;
        case 'listTags':
          return (await adapter.listTags()) as VaultQueryData<Q['op']>;
        case 'listScopedAssetTags':
          return (await adapter.listScopedAssetTags(
            query.filter ?? { kind: 'all' }
          )) as VaultQueryData<Q['op']>;
        case 'listLessons':
          return (await adapter.listLessons(
            query.input?.filter ?? { kind: 'all' },
            query.input?.tagId,
            query.input?.searchQuery
          )) as VaultQueryData<Q['op']>;
        case 'getLesson':
          return (await adapter.getLesson(query.id)) as VaultQueryData<Q['op']>;
        case 'listAssets':
          return (await adapter.listAssets({
            filter: query.input?.filter ?? { kind: 'all' },
            tagIds: query.input?.tagIds,
            kind: query.input?.kind,
            unusedOnly: query.input?.unusedOnly,
            searchQuery: query.input?.searchQuery,
          })) as VaultQueryData<Q['op']>;
        case 'listAssetLessons':
          return (await adapter.listAssetLessons(query.assetId)) as VaultQueryData<Q['op']>;
        case 'estimateBundleSize':
          return (await adapter.estimateBundleSize(query.lessonIds)) as VaultQueryData<Q['op']>;
        default:
          return assertNever(query);
      }
    },

    async mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>> {
      switch (mutation.op) {
        case 'createTheme':
          return (await adapter.createTheme(mutation.input)) as VaultMutationData<M['op']>;
        case 'updateTheme':
          return (await adapter.updateTheme(mutation.input)) as VaultMutationData<M['op']>;
        case 'reorderThemes':
          return (await adapter.reorderThemes(mutation.orderedIds)) as VaultMutationData<M['op']>;
        case 'deleteTheme':
          await adapter.deleteTheme(mutation.id);
          return null as VaultMutationData<M['op']>;
        case 'createLesson':
          return (await adapter.createLesson(mutation.input)) as VaultMutationData<M['op']>;
        case 'createLessonFromAssets':
          return (await adapter.createLessonFromAssets(
            mutation.input.assetIds,
            mutation.input.themeIds
          )) as VaultMutationData<M['op']>;
        case 'updateLesson':
          return (await adapter.updateLesson(mutation.input)) as VaultMutationData<M['op']>;
        case 'setLessonThemes':
          return (await adapter.setLessonThemes(
            mutation.lessonId,
            mutation.themeIds
          )) as VaultMutationData<M['op']>;
        case 'setLessonCoverAsset':
          return (await adapter.setLessonCoverAsset(
            mutation.lessonId,
            mutation.assetId ?? null
          )) as VaultMutationData<M['op']>;
        case 'deleteLesson':
          await adapter.deleteLesson(mutation.id);
          return null as VaultMutationData<M['op']>;
        case 'attachTagToLesson':
          return (await adapter.attachTagToLesson(
            mutation.lessonId,
            mutation.name
          )) as VaultMutationData<M['op']>;
        case 'detachTagFromLesson':
          return (await adapter.detachTagFromLesson(
            mutation.lessonId,
            mutation.tagId
          )) as VaultMutationData<M['op']>;
        case 'attachTagToAsset':
          return (await adapter.attachTagToAsset(
            mutation.assetId,
            mutation.name
          )) as VaultMutationData<M['op']>;
        case 'detachTagFromAsset':
          return (await adapter.detachTagFromAsset(
            mutation.assetId,
            mutation.tagId
          )) as VaultMutationData<M['op']>;
        case 'addProp':
          return (await adapter.addProp(
            mutation.lessonId,
            mutation.label
          )) as VaultMutationData<M['op']>;
        case 'updateProp':
          return (await adapter.updateProp(
            mutation.id,
            mutation.label
          )) as VaultMutationData<M['op']>;
        case 'reorderProps':
          return (await adapter.reorderProps(
            mutation.lessonId,
            mutation.orderedIds
          )) as VaultMutationData<M['op']>;
        case 'deleteProp':
          await adapter.deleteProp(mutation.id);
          return null as VaultMutationData<M['op']>;
        case 'createTextAsset':
          return (await adapter.createTextAsset(mutation.input)) as VaultMutationData<M['op']>;
        case 'importFileAssets':
          return (await adapter.importFileAssets(mutation.input)) as VaultMutationData<M['op']>;
        case 'updateAsset':
          return (await adapter.updateAsset(mutation.input)) as VaultMutationData<M['op']>;
        case 'setAssetThemes':
          return (await adapter.setAssetThemes(
            mutation.assetId,
            mutation.themeIds
          )) as VaultMutationData<M['op']>;
        case 'linkAssetsToLesson':
          return (await adapter.linkAssetsToLesson(
            mutation.lessonId,
            mutation.assetIds
          )) as VaultMutationData<M['op']>;
        case 'unlinkAssetFromLesson':
          return (await adapter.unlinkAssetFromLesson(
            mutation.lessonId,
            mutation.assetId
          )) as VaultMutationData<M['op']>;
        case 'bulkUpdateAssetMetadata': {
          const tagNames = mutation.input.tagNames ?? [];
          const themeIds = mutation.input.themeIds ?? [];
          if (tagNames.length === 0 && themeIds.length === 0) {
            throw new Error('Provide at least one Tag or Theme to apply.');
          }
          let updated: Asset[] = [];
          if (tagNames.length > 0) {
            updated = await adapter.bulkAddAssetTags(mutation.input.assetIds, tagNames);
          }
          if (themeIds.length > 0) {
            updated = await adapter.bulkAddAssetThemes(mutation.input.assetIds, themeIds);
          }
          return updated as VaultMutationData<M['op']>;
        }
        case 'trashOriginalFiles':
          return (await adapter.trashOriginalFiles(mutation.paths)) as VaultMutationData<M['op']>;
        case 'deleteAsset':
          await adapter.deleteAsset(mutation.assetId);
          return null as VaultMutationData<M['op']>;
        case 'exportBundleZip':
          return (await adapter.exportBundleZip(mutation.lessonIds)) as VaultMutationData<M['op']>;
        default:
          return assertNever(mutation);
      }
    },
  };

  const shell: DesktopShellAdapter = {
    pickFolder: (options) => adapter.pickFolder(options),
    pickFiles: (options) => adapter.pickFiles(options),
    onFileDrop: (handler) => adapter.onFileDrop(handler),
    isCommandKeyPressed: () => adapter.isCommandKeyPressed(),
    convertFileSrc: (filePath) => adapter.convertFileSrc(filePath),
    resolveAssetUrl: (_vaultRoot, relativePath) => adapter.resolveAssetUrl(relativePath),
    openAssetInDefaultApp: (assetId) => adapter.openAssetInDefaultApp(assetId),
    revealAssetInFinder: (assetId) => adapter.revealAssetInFinder(assetId),
  };

  return { vault, shell };
}
