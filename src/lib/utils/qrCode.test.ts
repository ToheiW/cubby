import { describe, expect, it } from 'vitest';
import {
  computeReedSolomonEcc,
  encodeQrMatrix,
  encodeQrSvg,
  getVersionDataCodewordsM,
  getVersionTotalCodewords,
} from './qrCode';

function assertFinderPattern(modules: boolean[][], top: number, left: number) {
  for (let dr = 0; dr < 7; dr++) {
    for (let dc = 0; dc < 7; dc++) {
      const onOuter = dr === 0 || dr === 6 || dc === 0 || dc === 6;
      const inInner = dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
      expect(modules[top + dr][left + dc]).toBe(onOuter || inInner);
    }
  }
}

describe('qrCode ISO/IEC 18004 encoder', () => {
  it('computes exact ISO/IEC 18004 total and data codewords across Versions 1..20', () => {
    expect(getVersionTotalCodewords(1)).toBe(26);
    expect(getVersionDataCodewordsM(1)).toBe(16);

    expect(getVersionTotalCodewords(2)).toBe(44);
    expect(getVersionDataCodewordsM(2)).toBe(28);

    expect(getVersionTotalCodewords(7)).toBe(196);
    expect(getVersionDataCodewordsM(7)).toBe(124);

    expect(getVersionTotalCodewords(10)).toBe(346);
    expect(getVersionDataCodewordsM(10)).toBe(216);

    expect(getVersionTotalCodewords(20)).toBe(1085);
    expect(getVersionDataCodewordsM(20)).toBe(669);
  });

  it('matches known ISO/IEC 18004 Reed-Solomon ECC test vector for Version 1-M', () => {
    // Standard ISO/IEC 18004 Annex I example ("01234567" in Version 1-M, 16 data -> 10 ECC bytes)
    const data = new Uint8Array([
      0x10, 0x20, 0x0c, 0x56, 0x61, 0x80, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec,
      0x11,
    ]);
    const ecc = computeReedSolomonEcc(data, 10);
    expect(Array.from(ecc)).toEqual([165, 36, 212, 193, 237, 54, 199, 135, 44, 85]);
  });

  it('produces valid finder, separator, timing, dark-module, and alignment structures', () => {
    const qr = encodeQrMatrix('https://cubby.local/sync');
    expect(qr.version).toBe(2);
    expect(qr.size).toBe(25);
    expect(qr.mask).toBeGreaterThanOrEqual(0);
    expect(qr.mask).toBeLessThanOrEqual(7);

    // Three 7x7 finder patterns
    assertFinderPattern(qr.modules, 0, 0);
    assertFinderPattern(qr.modules, 0, qr.size - 7);
    assertFinderPattern(qr.modules, qr.size - 7, 0);

    // Separators around top-left finder
    for (let i = 0; i < 8; i++) {
      expect(qr.modules[7][i]).toBe(false);
      expect(qr.modules[i][7]).toBe(false);
    }

    // Timing patterns (row 6 and col 6 between finders)
    for (let i = 8; i < qr.size - 8; i++) {
      expect(qr.modules[6][i]).toBe(i % 2 === 0);
      expect(qr.modules[i][6]).toBe(i % 2 === 0);
    }

    // Dark module at (4 * version + 9, 8)
    expect(qr.modules[4 * qr.version + 9][8]).toBe(true);

    // Version 2 alignment pattern centered at (18, 18)
    expect(qr.modules[18][18]).toBe(true);
    expect(qr.modules[17][18]).toBe(false);
    expect(qr.modules[16][18]).toBe(true);
  });

  it('encodes realistic Cubby QrPairingPayload JSON into a valid SVG path with 4-module quiet zone', () => {
    const payload = JSON.stringify({
      version: 1,
      host: '192.168.1.42',
      port: 54321,
      vaultId: '0194b3c0-1234-7000-8000-abcdef123456',
      certFingerprint: 'a'.repeat(64),
      pairingCode: 'AB12-CD34-EF56',
      fallbackHosts: ['100.64.12.8'],
      expiresAt: '2026-12-13T02:23:31Z',
    });

    const svg = encodeQrSvg(payload);
    expect(svg.version).toBeGreaterThanOrEqual(9);
    expect(svg.version).toBeLessThanOrEqual(15);
    expect(svg.viewBoxSize).toBe(svg.size + 8);
    expect(svg.pathData).toMatch(/^M\d+,\d+h\d+v1h-\d+z/);
    expect(svg.pathData.length).toBeGreaterThan(500);
  });

  it('throws a clear error if payload exceeds Version 20-M capacity', () => {
    expect(() => encodeQrMatrix('x'.repeat(700))).toThrow(/exceeds maximum supported byte length/);
  });
});
