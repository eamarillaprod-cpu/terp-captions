import { describe, expect, it } from 'vitest';
import { computeMaxVisibleLines } from './useExactLineCapacity';

describe('computeMaxVisibleLines', () => {
  it('computes exact integer lines and viewport height for standard 20px font', () => {
    // 20 * 1.35 = 27px line height
    const m = computeMaxVisibleLines(120, 20);
    expect(m.lineHeightPx).toBe(27);
    expect(m.maxLines).toBe(4); // floor(120 / 27) = 4
    expect(m.viewportHeightPx).toBe(108);
  });

  it('never returns fewer than 1 line even on very compact windows', () => {
    const m = computeMaxVisibleLines(10, 28);
    expect(m.lineHeightPx).toBe(38);
    expect(m.maxLines).toBe(1);
    expect(m.viewportHeightPx).toBe(38);
  });

  it('reduces visible lines proportionally when font size increases', () => {
    const smallFont = computeMaxVisibleLines(200, 14);
    const largeFont = computeMaxVisibleLines(200, 32);
    expect(smallFont.maxLines).toBeGreaterThan(largeFont.maxLines);
    expect(largeFont.viewportHeightPx).toBeLessThanOrEqual(200);
  });
});
