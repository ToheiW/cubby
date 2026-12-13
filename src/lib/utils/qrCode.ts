/**
 * Zero-dependency ISO/IEC 18004 QR Code encoder (Byte mode, Error Correction Level M,
 * Versions 1–20, up to 666 UTF-8 bytes) with compact crisp-edged SVG path rendering.
 */

export interface QrMatrix {
  version: number;
  size: number;
  mask: number;
  /** Row-major boolean modules (`true` = dark, `false` = light). */
  modules: boolean[][];
}

// ISO/IEC 18004 Table 9 — EC Level M (Versions 1..20): [ecCodewordsPerBlock, numBlocks]
const EC_M_TABLE: ReadonlyArray<readonly [ecPerBlock: number, numBlocks: number]> = [
  [10, 1], // V1
  [16, 1], // V2
  [26, 1], // V3
  [18, 2], // V4
  [24, 2], // V5
  [16, 4], // V6
  [18, 4], // V7
  [22, 4], // V8
  [22, 5], // V9
  [26, 5], // V10
  [30, 5], // V11
  [22, 8], // V12
  [22, 9], // V13
  [24, 9], // V14
  [24, 10], // V15
  [28, 10], // V16
  [28, 11], // V17
  [26, 13], // V18
  [26, 14], // V19
  [26, 16], // V20
];

// ISO/IEC 18004 Annex E — Alignment pattern center coordinates (Versions 1..20)
const ALIGNMENT_POSITIONS: ReadonlyArray<readonly number[]> = [
  [], // V1
  [6, 18], // V2
  [6, 22], // V3
  [6, 26], // V4
  [6, 30], // V5
  [6, 34], // V6
  [6, 22, 38], // V7
  [6, 24, 42], // V8
  [6, 26, 46], // V9
  [6, 28, 50], // V10
  [6, 30, 54], // V11
  [6, 32, 58], // V12
  [6, 34, 62], // V13
  [6, 26, 46, 66], // V14
  [6, 26, 48, 70], // V15
  [6, 26, 50, 74], // V16
  [6, 30, 54, 78], // V17
  [6, 30, 56, 82], // V18
  [6, 30, 58, 86], // V19
  [6, 34, 62, 90], // V20
];

// GF(256) tables with primitive polynomial 0x11D (x^8 + x^4 + x^3 + x^2 + 1)
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) {
      x ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
}

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) {
    return 0;
  }
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function reedSolomonGenerator(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], root);
    }
    poly = next;
  }
  return poly;
}

export function computeReedSolomonEcc(data: Uint8Array, ecLength: number): Uint8Array {
  const gen = reedSolomonGenerator(ecLength);
  const rem = new Uint8Array(ecLength);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i] ^ rem[0];
    rem.copyWithin(0, 1);
    rem[ecLength - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ecLength; j++) {
        rem[j] ^= gfMul(gen[j + 1], factor);
      }
    }
  }
  return rem;
}

export function getVersionTotalCodewords(version: number): number {
  const size = 17 + 4 * version;
  const alignCount = ALIGNMENT_POSITIONS[version - 1].length;
  let functionModules = 192 + 2 * (size - 16) + 31;
  if (version >= 7) {
    functionModules += 36;
  }
  if (alignCount > 0) {
    functionModules += (alignCount * alignCount - 3) * 25 - 2 * (alignCount - 2) * 5;
  }
  return Math.floor((size * size - functionModules) / 8);
}

export function getVersionDataCodewordsM(version: number): number {
  const [ecPerBlock, numBlocks] = EC_M_TABLE[version - 1];
  return getVersionTotalCodewords(version) - ecPerBlock * numBlocks;
}

function selectVersionForByteLength(byteLength: number): number {
  for (let version = 1; version <= EC_M_TABLE.length; version++) {
    const dataCodewords = getVersionDataCodewordsM(version);
    const countBits = version <= 9 ? 8 : 16;
    const headerBits = 4 + countBits;
    const capacityBytes = Math.floor((dataCodewords * 8 - headerBits) / 8);
    if (byteLength <= capacityBytes) {
      return version;
    }
  }
  throw new Error(
    `QR payload exceeds maximum supported byte length (${byteLength} bytes; max supported is Version 20-M)`
  );
}

function encodeDataCodewords(bytes: Uint8Array, version: number): Uint8Array {
  const totalDataCodewords = getVersionDataCodewordsM(version);
  const totalBits = totalDataCodewords * 8;
  const bits: number[] = [];

  const pushBits = (value: number, width: number) => {
    for (let i = width - 1; i >= 0; i--) {
      bits.push((value >>> i) & 1);
    }
  };

  // Mode indicator: Byte mode = 0100
  pushBits(0b0100, 4);
  // Character count indicator: 8 bits (V1–9) or 16 bits (V10–40)
  pushBits(bytes.length, version <= 9 ? 8 : 16);
  for (const byte of bytes) {
    pushBits(byte, 8);
  }

  // Terminator (up to 4 zero bits)
  const terminatorLen = Math.min(4, totalBits - bits.length);
  for (let i = 0; i < terminatorLen; i++) {
    bits.push(0);
  }
  // Pad to byte boundary
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const out = new Uint8Array(totalDataCodewords);
  const writtenBytes = bits.length / 8;
  for (let i = 0; i < writtenBytes; i++) {
    let val = 0;
    for (let b = 0; b < 8; b++) {
      val = (val << 1) | bits[i * 8 + b];
    }
    out[i] = val;
  }

  // Pad codewords alternating 0xEC, 0x11
  let padToggle = false;
  for (let i = writtenBytes; i < totalDataCodewords; i++) {
    out[i] = padToggle ? 0x11 : 0xec;
    padToggle = !padToggle;
  }
  return out;
}

function interleaveBlocks(dataCodewords: Uint8Array, version: number): Uint8Array {
  const [ecPerBlock, numBlocks] = EC_M_TABLE[version - 1];
  const totalData = dataCodewords.length;
  const numLongBlocks = totalData % numBlocks;
  const numShortBlocks = numBlocks - numLongBlocks;
  const shortLen = Math.floor(totalData / numBlocks);

  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  let offset = 0;
  for (let i = 0; i < numBlocks; i++) {
    const len = i < numShortBlocks ? shortLen : shortLen + 1;
    const block = dataCodewords.subarray(offset, offset + len);
    offset += len;
    dataBlocks.push(block);
    ecBlocks.push(computeReedSolomonEcc(block, ecPerBlock));
  }

  const maxDataLen = shortLen + (numLongBlocks > 0 ? 1 : 0);
  const result = new Uint8Array(totalData + ecPerBlock * numBlocks);
  let pos = 0;

  for (let col = 0; col < maxDataLen; col++) {
    for (let b = 0; b < numBlocks; b++) {
      if (col < dataBlocks[b].length) {
        result[pos++] = dataBlocks[b][col];
      }
    }
  }
  for (let col = 0; col < ecPerBlock; col++) {
    for (let b = 0; b < numBlocks; b++) {
      result[pos++] = ecBlocks[b][col];
    }
  }
  return result;
}

function computeFormatBitsM(mask: number): number {
  // EC Level M = 00
  const data = (0b00 << 3) | (mask & 0b111);
  let rem = data << 10;
  for (let i = 14; i >= 10; i--) {
    if ((rem >>> i) & 1) {
      rem ^= 0x537 << (i - 10);
    }
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function computeVersionBits(version: number): number {
  let rem = version << 12;
  for (let i = 17; i >= 12; i--) {
    if ((rem >>> i) & 1) {
      rem ^= 0x1f25 << (i - 12);
    }
  }
  return (version << 12) | rem;
}

function buildFunctionMatrix(version: number): {
  size: number;
  modules: boolean[][];
  isFunction: boolean[][];
} {
  const size = 17 + 4 * version;
  const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const isFunction = Array.from({ length: size }, () => Array<boolean>(size).fill(false));

  const setFunction = (r: number, c: number, dark: boolean) => {
    if (r >= 0 && r < size && c >= 0 && c < size) {
      modules[r][c] = dark;
      isFunction[r][c] = true;
    }
  };

  // Timing patterns
  for (let i = 0; i < size; i++) {
    setFunction(6, i, i % 2 === 0);
    setFunction(i, 6, i % 2 === 0);
  }

  // Three 7x7 Finder patterns + 1-module white separators
  const drawFinder = (top: number, left: number) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const r = top + dr;
        const c = left + dc;
        if (r < 0 || r >= size || c < 0 || c >= size) {
          continue;
        }
        const inOuter = dr >= 0 && dr <= 6 && dc >= 0 && dc <= 6;
        const onOuterBorder = dr === 0 || dr === 6 || dc === 0 || dc === 6;
        const inInner = dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
        setFunction(r, c, inOuter && (onOuterBorder || inInner));
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  // Alignment patterns
  const alignCoords = ALIGNMENT_POSITIONS[version - 1];
  for (let i = 0; i < alignCoords.length; i++) {
    for (let j = 0; j < alignCoords.length; j++) {
      // Skip corners overlapping the 3 finder patterns
      if (
        (i === 0 && j === 0) ||
        (i === 0 && j === alignCoords.length - 1) ||
        (i === alignCoords.length - 1 && j === 0)
      ) {
        continue;
      }
      const centerR = alignCoords[i];
      const centerC = alignCoords[j];
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dist = Math.max(Math.abs(dr), Math.abs(dc));
          setFunction(centerR + dr, centerC + dc, dist !== 1);
        }
      }
    }
  }

  // Reserve format info strips + dark module
  for (let i = 0; i <= 8; i++) {
    if (i !== 6) {
      setFunction(8, i, false);
      setFunction(i, 8, false);
    }
  }
  for (let i = 0; i < 8; i++) {
    setFunction(8, size - 1 - i, false);
  }
  for (let i = 0; i < 7; i++) {
    setFunction(size - 1 - i, 8, false);
  }
  // Dark module at (4 * version + 9, 8)
  setFunction(4 * version + 9, 8, true);

  // Version info blocks (V7+)
  if (version >= 7) {
    const bits = computeVersionBits(version);
    for (let i = 0; i < 18; i++) {
      const dark = ((bits >>> i) & 1) === 1;
      const a = Math.floor(i / 3);
      const b = size - 11 + (i % 3);
      setFunction(a, b, dark);
      setFunction(b, a, dark);
    }
  }

  return { size, modules, isFunction };
}

function drawFormatBits(modules: boolean[][], size: number, mask: number): void {
  const bits = computeFormatBitsM(mask);

  // Copy 1: around top-left finder
  for (let i = 0; i <= 5; i++) {
    modules[8][i] = ((bits >>> (14 - i)) & 1) === 1;
  }
  modules[8][7] = ((bits >>> 8) & 1) === 1;
  modules[8][8] = ((bits >>> 7) & 1) === 1;
  modules[7][8] = ((bits >>> 6) & 1) === 1;
  for (let i = 0; i <= 5; i++) {
    modules[5 - i][8] = ((bits >>> (5 - i)) & 1) === 1;
  }

  // Copy 2: bottom-left vertical + top-right horizontal
  for (let i = 0; i <= 6; i++) {
    modules[size - 1 - i][8] = ((bits >>> (14 - i)) & 1) === 1;
  }
  for (let i = 0; i <= 7; i++) {
    modules[8][size - 8 + i] = ((bits >>> (7 - i)) & 1) === 1;
  }
}

function placeCodewords(
  modules: boolean[][],
  isFunction: boolean[][],
  size: number,
  codewords: Uint8Array
): void {
  let bitIndex = 0;
  const totalBits = codewords.length * 8;
  let upward = true;

  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) {
      right = 5;
    }
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const c = right - dx;
        if (!isFunction[r][c]) {
          let dark = false;
          if (bitIndex < totalBits) {
            const byte = codewords[bitIndex >>> 3];
            dark = ((byte >>> (7 - (bitIndex & 7))) & 1) === 1;
            bitIndex++;
          }
          modules[r][c] = dark;
        }
      }
    }
    upward = !upward;
  }
}

function maskCondition(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    case 7:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      return false;
  }
}

function applyMask(
  base: boolean[][],
  isFunction: boolean[][],
  size: number,
  mask: number
): boolean[][] {
  const out = base.map((row) => row.slice());
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (!isFunction[r][c] && maskCondition(mask, r, c)) {
        out[r][c] = !out[r][c];
      }
    }
  }
  drawFormatBits(out, size, mask);
  return out;
}

function scorePenalty(modules: boolean[][], size: number): number {
  let penalty = 0;

  // Rule 1: 5+ consecutive same-color modules in rows/columns
  const scoreRuns = (get: (i: number) => boolean) => {
    let runColor = get(0);
    let runLen = 1;
    for (let i = 1; i < size; i++) {
      const cur = get(i);
      if (cur === runColor) {
        runLen++;
      } else {
        if (runLen >= 5) {
          penalty += 3 + (runLen - 5);
        }
        runColor = cur;
        runLen = 1;
      }
    }
    if (runLen >= 5) {
      penalty += 3 + (runLen - 5);
    }
  };

  for (let r = 0; r < size; r++) {
    scoreRuns((c) => modules[r][c]);
  }
  for (let c = 0; c < size; c++) {
    scoreRuns((r) => modules[r][c]);
  }

  // Rule 2: 2x2 blocks of same color
  for (let r = 0; r < size - 1; r++) {
    for (let c = 0; c < size - 1; c++) {
      const v = modules[r][c];
      if (v === modules[r][c + 1] && v === modules[r + 1][c] && v === modules[r + 1][c + 1]) {
        penalty += 3;
      }
    }
  }

  // Rule 3: finder-like 1:1:3:1:1 patterns with 4 light modules on either side
  const isFinderLike = (get: (i: number) => boolean, start: number): boolean => {
    const a =
      get(start) &&
      !get(start + 1) &&
      get(start + 2) &&
      get(start + 3) &&
      get(start + 4) &&
      !get(start + 5) &&
      get(start + 6) &&
      !get(start + 7) &&
      !get(start + 8) &&
      !get(start + 9) &&
      !get(start + 10);
    const b =
      !get(start) &&
      !get(start + 1) &&
      !get(start + 2) &&
      !get(start + 3) &&
      get(start + 4) &&
      !get(start + 5) &&
      get(start + 6) &&
      get(start + 7) &&
      get(start + 8) &&
      !get(start + 9) &&
      get(start + 10);
    return a || b;
  };
  for (let r = 0; r < size; r++) {
    for (let c = 0; c <= size - 11; c++) {
      if (isFinderLike((i) => modules[r][i], c)) {
        penalty += 40;
      }
    }
  }
  for (let c = 0; c < size; c++) {
    for (let r = 0; r <= size - 11; r++) {
      if (isFinderLike((i) => modules[i][c], r)) {
        penalty += 40;
      }
    }
  }

  // Rule 4: proportion of dark modules relative to 50%
  let darkCount = 0;
  for (let r = 0; r < size; r++) {
    for (let c = 0; c < size; c++) {
      if (modules[r][c]) {
        darkCount++;
      }
    }
  }
  const total = size * size;
  const k = Math.floor(Math.abs(darkCount * 20 - total * 10) / total);
  penalty += k * 10;

  return penalty;
}

/**
 * Encodes an arbitrary UTF-8 string into an ISO/IEC 18004 QR Code matrix (EC Level M).
 */
export function encodeQrMatrix(text: string): QrMatrix {
  const bytes = new TextEncoder().encode(text);
  const version = selectVersionForByteLength(bytes.length);
  const dataCodewords = encodeDataCodewords(bytes, version);
  const finalCodewords = interleaveBlocks(dataCodewords, version);

  const { size, modules: base, isFunction } = buildFunctionMatrix(version);
  placeCodewords(base, isFunction, size, finalCodewords);

  let bestMask = 0;
  let bestScore = Number.POSITIVE_INFINITY;
  let bestModules = base;

  for (let mask = 0; mask < 8; mask++) {
    const candidate = applyMask(base, isFunction, size, mask);
    const score = scorePenalty(candidate, size);
    if (score < bestScore) {
      bestScore = score;
      bestMask = mask;
      bestModules = candidate;
    }
  }

  return {
    version,
    size,
    mask: bestMask,
    modules: bestModules,
  };
}

/**
 * Converts a `QrMatrix` into a single compact SVG `<path>` `d` attribute string
 * using horizontal run-length merging for crisp rendering and small DOM size.
 */
export function qrMatrixToSvgPath(matrix: QrMatrix, quietZone = 4): string {
  const parts: string[] = [];
  const { size, modules } = matrix;
  for (let r = 0; r < size; r++) {
    const row = modules[r];
    let c = 0;
    while (c < size) {
      if (!row[c]) {
        c++;
        continue;
      }
      const start = c;
      while (c < size && row[c]) {
        c++;
      }
      const runWidth = c - start;
      parts.push(`M${start + quietZone},${r + quietZone}h${runWidth}v1h-${runWidth}z`);
    }
  }
  return parts.join('');
}

export interface QrSvgData {
  version: number;
  size: number;
  viewBoxSize: number;
  mask: number;
  pathData: string;
}

export function encodeQrSvg(text: string, quietZone = 4): QrSvgData {
  const matrix = encodeQrMatrix(text);
  return {
    version: matrix.version,
    size: matrix.size,
    viewBoxSize: matrix.size + quietZone * 2,
    mask: matrix.mask,
    pathData: qrMatrixToSvgPath(matrix, quietZone),
  };
}
