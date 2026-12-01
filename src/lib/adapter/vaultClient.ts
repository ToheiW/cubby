import type {
  VaultMutation,
  VaultMutationReply,
  VaultQuery,
  VaultQueryReply,
  VaultReply,
  VaultRequest,
  VaultSessionCmd,
  VaultSessionReply,
} from '$lib/bindings';

export type VaultSessionData<Op extends VaultSessionCmd['op']> = Extract<
  VaultSessionReply,
  { op: Op }
>['data'];

export type VaultQueryData<Op extends VaultQuery['op']> = Extract<
  VaultQueryReply,
  { op: Op }
>['data'];

export type VaultMutationData<Op extends VaultMutation['op']> = Extract<
  VaultMutationReply,
  { op: Op }
>['data'];

/**
 * Narrow, 3-entry-point port for all Vault domain persistence operations.
 * Return types are inferred strictly from each operation's `op` discriminator
 * generated from Rust via `tauri-specta` v2.
 */
export interface VaultClient {
  session<C extends VaultSessionCmd>(cmd: C): Promise<VaultSessionData<C['op']>>;
  query<Q extends VaultQuery>(query: Q): Promise<VaultQueryData<Q['op']>>;
  mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>>;
}

export type VaultTransport = (request: VaultRequest) => Promise<VaultReply>;

function assertExpectedReply(
  reply: VaultReply,
  expectedChannel: VaultReply['channel'],
  expectedOp: string
): unknown {
  if (reply.channel !== expectedChannel) {
    throw new Error(
      `Vault IPC channel mismatch: expected "${expectedChannel}", received "${reply.channel}"`
    );
  }
  if (reply.payload.op !== expectedOp) {
    throw new Error(
      `Vault IPC op mismatch on "${expectedChannel}": expected "${expectedOp}", received "${reply.payload.op}"`
    );
  }
  return reply.payload.data;
}

export function createVaultClientFromTransport(transport: VaultTransport): VaultClient {
  return {
    async session<C extends VaultSessionCmd>(cmd: C): Promise<VaultSessionData<C['op']>> {
      const reply = await transport({ channel: 'session', payload: cmd });
      return assertExpectedReply(reply, 'session', cmd.op) as VaultSessionData<C['op']>;
    },

    async query<Q extends VaultQuery>(query: Q): Promise<VaultQueryData<Q['op']>> {
      const reply = await transport({ channel: 'query', payload: query });
      return assertExpectedReply(reply, 'query', query.op) as VaultQueryData<Q['op']>;
    },

    async mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>> {
      const reply = await transport({ channel: 'mutate', payload: mutation });
      return assertExpectedReply(reply, 'mutate', mutation.op) as VaultMutationData<M['op']>;
    },
  };
}
