import { useEffect, useState, type RefObject } from 'react';

export const CAPTION_LINE_HEIGHT_RATIO = 1.35;

export interface LineCapacityMetrics {
  lineHeightPx: number;
  maxLines: number;
  viewportHeightPx: number;
}

/**
 * Computes the exact integer number of complete lines that fit inside `containerHeightPx`
 * for the given `fontSizePx`, preventing partially clipped top/bottom lines.
 */
export function computeMaxVisibleLines(
  containerHeightPx: number,
  fontSizePx: number,
  lineHeightRatio = CAPTION_LINE_HEIGHT_RATIO,
): LineCapacityMetrics {
  const safeFont = Math.max(10, Math.round(fontSizePx));
  const lineHeightPx = Math.max(12, Math.round(safeFont * lineHeightRatio));
  const safeHeight = Math.max(0, containerHeightPx);
  const maxLines = Math.max(1, Math.floor(safeHeight / lineHeightPx));
  return {
    lineHeightPx,
    maxLines,
    viewportHeightPx: maxLines * lineHeightPx,
  };
}

export function useExactLineCapacity(
  containerRef: RefObject<HTMLElement | null>,
  fontSizePx: number,
): LineCapacityMetrics {
  const [heightPx, setHeightPx] = useState<number>(0);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const update = () => {
      setHeightPx(el.clientHeight);
    };
    update();

    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      for (const entry of entries) {
        setHeightPx(entry.contentRect.height);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [containerRef]);

  return computeMaxVisibleLines(heightPx, fontSizePx);
}
