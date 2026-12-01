import type { VaultMutation } from '$lib/bindings';
import type { VaultClient, VaultMutationData } from '$lib/adapter/vaultClient';

export type VaultFaultMap = Partial<Record<VaultMutation['op'], string | Error | null>>;

export interface FaultControllableVaultClient extends VaultClient {
  setFault(op: VaultMutation['op'], error: string | Error | null): void;
  clearFaults(): void;
}

/**
 * Tiny non-fake interceptor wrapping `VaultClient.mutate` for targeted disk-error
 * simulation without altering or faking any Rust Vault state (ADR-0004).
 */
export function withVaultFaults(
  client: VaultClient,
  initialFaults: VaultFaultMap = {}
): FaultControllableVaultClient {
  const faults = new Map<VaultMutation['op'], string | Error>();
  for (const [op, err] of Object.entries(initialFaults) as Array<
    [VaultMutation['op'], string | Error | null | undefined]
  >) {
    if (err != null) faults.set(op, err);
  }

  return {
    session: (cmd) => client.session(cmd),
    query: (q) => client.query(q),
    mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>> {
      const fault = faults.get(mutation.op);
      if (fault !== undefined) {
        return Promise.reject(fault instanceof Error ? fault : new Error(fault));
      }
      return client.mutate(mutation);
    },
    setFault(op, error) {
      if (error == null) faults.delete(op);
      else faults.set(op, error);
    },
    clearFaults() {
      faults.clear();
    },
  };
}
