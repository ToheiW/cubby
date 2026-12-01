import { commands, type Result, type VaultReply, type VaultRequest } from '$lib/bindings';
import { createVaultClientFromTransport, type VaultClient } from './vaultClient';

export function unwrapSpectaResult<T>(result: Result<T, string>): T {
  if (result.status === 'ok') {
    return result.data;
  }
  const message =
    typeof result.error === 'string' && result.error.length > 0
      ? result.error
      : String(result.error);
  throw new Error(message);
}

export type TauriVaultExecutor = (request: VaultRequest) => Promise<Result<VaultReply, string>>;

export function createTauriVaultClient(
  executor: TauriVaultExecutor = commands.vaultExecute
): VaultClient {
  return createVaultClientFromTransport(async (request) => {
    const result = await executor(request);
    return unwrapSpectaResult(result);
  });
}
