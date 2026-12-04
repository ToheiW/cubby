import fs from 'node:fs';
import zlib from 'node:zlib';

interface ZipEntryMeta {
  name: string;
  compressionMethod: number;
  compressedSize: number;
  localHeaderOffset: number;
}

function parseZipCentralDirectory(bytes: Uint8Array, zipPath: string): ZipEntryMeta[] {
  if (bytes.length <= 22) {
    throw new Error(`Invalid ZIP archive (too short: ${bytes.length} bytes): ${zipPath}`);
  }
  // Standard ZIP local file header magic: PK\x03\x04
  if (bytes[0] !== 0x50 || bytes[1] !== 0x4b || bytes[2] !== 0x03 || bytes[3] !== 0x04) {
    throw new Error(`Invalid ZIP archive (missing local file header magic): ${zipPath}`);
  }

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const minEocdOffset = Math.max(0, bytes.length - 65_557);
  let eocdOffset = -1;
  for (let offset = bytes.length - 22; offset >= minEocdOffset; offset--) {
    if (view.getUint32(offset, true) === 0x06054b50) {
      eocdOffset = offset;
      break;
    }
  }
  if (eocdOffset === -1) {
    throw new Error(`End-of-Central-Directory record not found in ${zipPath}`);
  }

  const totalEntries = view.getUint16(eocdOffset + 10, true);
  let pos = view.getUint32(eocdOffset + 16, true);
  const decoder = new TextDecoder('utf-8');
  const entries: ZipEntryMeta[] = [];

  for (let i = 0; i < totalEntries; i++) {
    if (view.getUint32(pos, true) !== 0x02014b50) {
      throw new Error(`Invalid Central Directory header at offset ${pos} in ${zipPath}`);
    }
    const compressionMethod = view.getUint16(pos + 10, true);
    const compressedSize = view.getUint32(pos + 20, true);
    const nameLen = view.getUint16(pos + 28, true);
    const extraLen = view.getUint16(pos + 30, true);
    const commentLen = view.getUint16(pos + 32, true);
    const localHeaderOffset = view.getUint32(pos + 42, true);
    const name = decoder.decode(bytes.subarray(pos + 46, pos + 46 + nameLen));
    entries.push({ name, compressionMethod, compressedSize, localHeaderOffset });
    pos += 46 + nameLen + extraLen + commentLen;
  }

  return entries;
}

/**
 * Reads entry names directly from a real `.zip` file's Central Directory on disk,
 * verifying ZIP local-file magic bytes and exact archive ordering without external deps.
 */
export function readZipEntryNames(zipPath: string): string[] {
  const bytes = fs.readFileSync(zipPath);
  return parseZipCentralDirectory(bytes, zipPath).map((entry) => entry.name);
}

/**
 * Reads and decompresses a single file entry from a real `.zip` file on disk.
 */
export function readZipEntryBytes(zipPath: string, entryName: string): Uint8Array {
  const bytes = fs.readFileSync(zipPath);
  const entries = parseZipCentralDirectory(bytes, zipPath);
  const target = entries.find((entry) => entry.name === entryName);
  if (!target) {
    throw new Error(
      `Entry "${entryName}" not found in ${zipPath}. Available entries: ${entries.map((e) => e.name).join(', ')}`
    );
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const localPos = target.localHeaderOffset;
  if (view.getUint32(localPos, true) !== 0x04034b50) {
    throw new Error(`Invalid local file header at offset ${localPos} for "${entryName}" in ${zipPath}`);
  }
  const localNameLen = view.getUint16(localPos + 26, true);
  const localExtraLen = view.getUint16(localPos + 28, true);
  const dataStart = localPos + 30 + localNameLen + localExtraLen;
  const compressed = bytes.subarray(dataStart, dataStart + target.compressedSize);

  if (target.compressionMethod === 0) {
    return new Uint8Array(compressed);
  }
  if (target.compressionMethod === 8) {
    return zlib.inflateRawSync(compressed);
  }
  throw new Error(`Unsupported ZIP compression method ${target.compressionMethod} for "${entryName}"`);
}

export function readZipTextEntry(zipPath: string, entryName: string): string {
  return new TextDecoder('utf-8').decode(readZipEntryBytes(zipPath, entryName));
}
