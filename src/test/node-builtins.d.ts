// Minimal Node.js built-in ambient types for Vitest test harness files under `src/test/`
// (used when `@types/node` is not installed as a direct project dependency).

declare interface NodeProcess {
  readonly env: Record<string, string | undefined>;
  readonly platform: string;
  cwd(): string;
  once(event: string, listener: (...args: unknown[]) => void): this;
  removeListener(event: string, listener: (...args: unknown[]) => void): this;
}

declare const process: NodeProcess;

declare module 'node:path' {
  export function basename(p: string): string;
  export function dirname(p: string): string;
  export function join(...paths: string[]): string;
  export function resolve(...paths: string[]): string;
  export function isAbsolute(p: string): boolean;
  export default {
    basename,
    dirname,
    join,
    resolve,
    isAbsolute,
  };
}

declare module 'node:url' {
  export function fileURLToPath(url: string | URL): string;
  export function pathToFileURL(path: string): URL;
}

declare module 'node:os' {
  export function tmpdir(): string;
  export default {
    tmpdir,
  };
}

declare module 'node:fs' {
  export interface Stats {
    size: number;
    mtimeMs: number;
    isFile(): boolean;
    isDirectory(): boolean;
  }
  export function existsSync(path: string): boolean;
  export function mkdirSync(path: string, options?: { recursive?: boolean }): string | undefined;
  export function statSync(path: string): Stats;
  export function readFileSync(path: string): Uint8Array;
  export function readFileSync(path: string, encoding: 'utf8'): string;
  export function readdirSync(path: string): string[];
  export function unlinkSync(path: string): void;
  export function renameSync(oldPath: string, newPath: string): void;
  export function writeFileSync(path: string, data: Uint8Array | string): void;
  export function utimesSync(path: string, atime: number | Date, mtime: number | Date): void;
  export default {
    existsSync,
    mkdirSync,
    statSync,
    readFileSync,
    readdirSync,
    unlinkSync,
    renameSync,
    writeFileSync,
    utimesSync,
  };
}

declare module 'node:child_process' {
  export interface ReadableStream {
    setEncoding(encoding: string): this;
    on(event: 'data', listener: (chunk: string) => void): this;
    on(event: string, listener: (...args: unknown[]) => void): this;
    unref?(): void;
  }

  export interface WritableStream {
    write(chunk: string, cb?: (err?: Error | null) => void): boolean;
    end(): void;
    unref?(): void;
  }

  export interface ChildProcessWithoutNullStreams {
    readonly pid?: number;
    readonly stdin: WritableStream;
    readonly stdout: ReadableStream;
    readonly stderr: ReadableStream;
    readonly exitCode: number | null;
    readonly killed: boolean;
    kill(signal?: string | number): boolean;
    unref(): void;
    on(event: 'error', listener: (err: Error) => void): this;
    on(event: 'exit', listener: (code: number | null, signal: string | null) => void): this;
    on(event: string, listener: (...args: unknown[]) => void): this;
    once(event: 'exit', listener: (code: number | null, signal: string | null) => void): this;
  }

  export interface SpawnOptions {
    cwd?: string;
    env?: Record<string, string | undefined>;
    stdio?: 'pipe' | 'inherit' | Array<'pipe' | 'inherit' | 'ignore'>;
  }

  export interface SpawnSyncOptions extends SpawnOptions {
    encoding?: 'utf8';
  }

  export interface SpawnSyncReturns {
    status: number | null;
    signal: string | null;
    stdout: string | null;
    stderr: string | null;
    error?: Error;
  }

  export function spawn(
    command: string,
    args?: readonly string[],
    options?: SpawnOptions
  ): ChildProcessWithoutNullStreams;

  export function spawnSync(
    command: string,
    args?: readonly string[],
    options?: SpawnSyncOptions
  ): SpawnSyncReturns;
}

declare module 'node:readline' {
  export interface Interface {
    on(event: 'line', listener: (line: string) => void): this;
    on(event: 'close', listener: () => void): this;
    close(): void;
  }

  export interface ReadLineOptions {
    input: unknown;
    crlfDelay?: number;
  }

  export function createInterface(options: ReadLineOptions): Interface;
}

declare module 'node:zlib' {
  export function inflateRawSync(buf: Uint8Array): Uint8Array;
  export default {
    inflateRawSync,
  };
}
