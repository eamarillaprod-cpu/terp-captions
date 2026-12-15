import { useEffect, useLayoutEffect, useRef } from 'react';
import { useExactLineCapacity } from '../hooks/useExactLineCapacity';
import { getLanguageMeta, type PaneId, type PaneTranscriptState } from '../types/captions';

interface CaptionPaneProps {
  paneId: PaneId;
  languageCode: string;
  isActive: boolean;
  isListening: boolean;
  audioLevel: number;
  fontSize: number;
  fontFamily: string;
  transcript: PaneTranscriptState;
  onActivate: (pane: PaneId) => void;
  onLinesCapacityChange?: (pane: PaneId, maxLines: number) => void;
  onTextContextMenu?: (payload: {
    x: number;
    y: number;
    text: string;
    paneId: PaneId;
    sourceLang: string;
  }) => void;
}

function extractWordAtPoint(x: number, y: number): string {
  const doc = document as Document & {
    caretRangeFromPoint?: (cx: number, cy: number) => Range | null;
  };
  const range = doc.caretRangeFromPoint?.(x, y);
  if (!range || range.startContainer.nodeType !== Node.TEXT_NODE) {
    return '';
  }
  const text = range.startContainer.textContent ?? '';
  const offset = range.startOffset;
  if (!text) return '';

  const isWordChar = (ch: string) => /[\p{L}\p{N}'’-]/u.test(ch);
  let start = offset;
  let end = offset;
  while (start > 0 && isWordChar(text[start - 1])) start--;
  while (end < text.length && isWordChar(text[end])) end++;
  return text.slice(start, end).trim();
}

export function CaptionPane({
  paneId,
  languageCode,
  isActive,
  isListening,
  audioLevel,
  fontSize,
  fontFamily,
  transcript,
  onActivate,
  onLinesCapacityChange,
  onTextContextMenu,
}: CaptionPaneProps) {
  const measureRef = useRef<HTMLDivElement>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const lang = getLanguageMeta(languageCode);

  const { lineHeightPx, maxLines, viewportHeightPx } = useExactLineCapacity(measureRef, fontSize);

  useEffect(() => {
    onLinesCapacityChange?.(paneId, maxLines);
  }, [paneId, maxLines, onLinesCapacityChange]);

  // Keep the latest line pinned cleanly to the bottom of the exact-line viewport.
  useLayoutEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
  }, [transcript.committedLines, transcript.interimText, viewportHeightPx, fontSize, fontFamily]);

  const hasText = transcript.committedLines.length > 0 || transcript.interimText.length > 0;
  const reactiveScale = isActive && isListening ? 1 + Math.min(0.6, audioLevel * 2.2) : 1;

  return (
    <div
      role="button"
      tabIndex={0}
      data-active={isActive ? 'true' : 'false'}
      aria-pressed={isActive}
      aria-label={`Panel ${lang.name}. ${isActive ? 'Idioma activo.' : 'Haz clic para activar este idioma.'}`}
      onClick={() => {
        const sel = window.getSelection()?.toString().trim();
        if (sel) return;
        onActivate(paneId);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        const selected = window.getSelection()?.toString().trim() ?? '';
        const text = selected || extractWordAtPoint(e.clientX, e.clientY);
        if (text && onTextContextMenu) {
          onTextContextMenu({
            x: e.clientX,
            y: e.clientY,
            text,
            paneId,
            sourceLang: languageCode,
          });
        }
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          onActivate(paneId);
        }
      }}
      className={[
        'caption-pane group relative flex min-h-0 min-w-0 flex-1 cursor-pointer flex-col overflow-hidden px-3.5 py-2.5 text-left transition-opacity duration-150 focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-sky-400',
        isActive ? 'opacity-100' : 'opacity-60 hover:opacity-85',
      ].join(' ')}
      style={{
        backgroundColor: isActive ? 'rgba(255, 255, 255, 0.035)' : 'transparent',
      }}
    >
      {/* Left accent bar indicating the active language pane */}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute inset-y-2 left-0 w-[3px] rounded-r-full transition-opacity duration-150"
        style={{
          backgroundColor: lang.accentHex,
          opacity: isActive ? 1 : 0,
        }}
      />

      {/* Minimalist pane header */}
      <div className="mb-1.5 flex shrink-0 items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <span
            className="inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 text-[11px] font-semibold tracking-wider uppercase"
            style={{
              backgroundColor: isActive ? lang.tintBg : 'rgba(255, 255, 255, 0.06)',
              color: isActive ? lang.accentHex : '#CBD5E1',
              border: `1px solid ${isActive ? `${lang.accentHex}55` : 'rgba(255,255,255,0.1)'}`,
            }}
          >
            <span
              aria-hidden="true"
              className="inline-block h-1.5 w-1.5 rounded-full transition-transform duration-75"
              style={{
                backgroundColor: isActive ? lang.accentHex : '#64748B',
                transform: `scale(${reactiveScale.toFixed(2)})`,
              }}
            />
            {lang.shortLabel}
          </span>
          <span className="text-[11px] font-medium text-slate-300/85">
            {isActive ? (isListening ? 'Escuchando' : 'Activo') : 'En espera'}
          </span>
        </div>

        <span className="text-[10px] font-medium text-slate-400/80 opacity-0 transition-opacity group-hover:opacity-100">
          {isActive ? `${maxLines} ${maxLines === 1 ? 'línea' : 'líneas'}` : 'Clic para activar'}
        </span>
      </div>

      {/* Exact-height measurement wrapper */}
      <div ref={measureRef} className="relative flex min-h-0 flex-1 flex-col justify-end overflow-hidden">
        <div
          ref={scrollerRef}
          className="caption-text-selectable w-full overflow-hidden break-words"
          style={{
            height: `${viewportHeightPx}px`,
            fontSize: `${fontSize}px`,
            lineHeight: `${lineHeightPx}px`,
            fontFamily: `"${fontFamily}", "Segoe UI", system-ui, sans-serif`,
          }}
        >
          {!hasText ? (
            <div
              className="flex h-full items-end text-slate-400/75"
              style={{ fontSize: `${Math.max(13, Math.round(fontSize * 0.78))}px` }}
            >
              {isActive
                ? `Listo para subtítulos en ${lang.name}...`
                : `${lang.name} (en espera)`}
            </div>
          ) : (
            <div className="flex min-h-full flex-col justify-end">
              {transcript.committedLines.map((line, i) => (
                <p key={`${i}-${line.slice(0, 12)}`} className="m-0 text-slate-50">
                  {line}
                </p>
              ))}
              {transcript.interimText ? (
                <p className="m-0 text-slate-300/80">{transcript.interimText}</p>
              ) : null}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
