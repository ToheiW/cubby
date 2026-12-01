import fs from 'node:fs';

/**
 * Reads entry names directly from a real `.zip` file's Central Directory on disk,
 * verifying ZIP local-file magic bytes and exact archive ordering without external deps.
 */
export function readZipEntryNames(zipPath: string): string[] {
  const bytes = fs.readFileSync(zipPath);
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
  const names: string[] = [];

  for (let i = 0; i < totalEntries; i++) {
    if (view.getUint32(pos, true) !== 0x02014b50) {
      throw new Error(`Invalid Central Directory header at offset ${pos} in ${zipPath}`);
    }
    const nameLen = view.getUint16(pos + 28, true);
    const extraLen = view.getUint16(pos + 30, true);
    const commentLen = view.getUint16(pos + 32, true);
    names.push(decoder.decode(bytes.subarray(pos + 46, pos + 46 + nameLen)));
    pos += 46 + nameLen + extraLen + commentLen;
  }

  return names;
}
