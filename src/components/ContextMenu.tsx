import { useEffect, useRef } from 'react';
import { Copy, Languages } from 'lucide-react';
import { getLanguageMeta } from '../types/captions';

export interface ContextMenuState {
  x: number;
  y: number;
  text: string;
  sourceLang: string;
  targetLang: string;
}

interface ContextMenuProps {
  menu: ContextMenuState | null;
  onClose: () => void;
  onTranslate: (menu: ContextMenuState) => void;
  onCopy: (text: string) => void;
}

export function ContextMenu({ menu, onClose, onTranslate, onCopy }: ContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menu) return;

    const handlePointerDown = (e: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose();
      }
    };
    const handleBlur = () => onClose();

    window.addEventListener('pointerdown', handlePointerDown);
    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('blur', handleBlur);
    return () => {
      window.removeEventListener('pointerdown', handlePointerDown);
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('blur', handleBlur);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  const srcMeta = getLanguageMeta(menu.sourceLang);
  const dstMeta = getLanguageMeta(menu.targetLang);
  const preview = menu.text.length > 22 ? `${menu.text.slice(0, 22)}…` : menu.text;

  const menuWidth = 236;
  const menuHeight = 84;
  const left = Math.max(6, Math.min(menu.x, window.innerWidth - menuWidth - 8));
  const top = Math.max(6, Math.min(menu.y, window.innerHeight - menuHeight - 8));

  return (
    <div
      ref={menuRef}
      role="menu"
      aria-label="Acciones de texto"
      className="fixed z-50 flex flex-col gap-0.5 rounded-xl border border-white/20 bg-slate-950/95 p-1 text-xs text-slate-100 shadow-2xl backdrop-blur-md"
      style={{ left: `${left}px`, top: `${top}px`, width: `${menuWidth}px` }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onTranslate(menu);
          onClose();
        }}
        className="flex items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-sky-500/20 hover:text-sky-200 focus-visible:outline-2 focus-visible:outline-sky-400"
      >
        <span className="flex min-w-0 items-center gap-2">
          <Languages className="h-3.5 w-3.5 shrink-0 text-sky-400" />
          <span className="truncate font-medium">Traducir &ldquo;{preview}&rdquo;</span>
        </span>
        <span className="shrink-0 rounded bg-white/10 px-1.5 py-0.5 text-[10px] font-semibold text-slate-300">
          {srcMeta.shortLabel} → {dstMeta.shortLabel}
        </span>
      </button>

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onCopy(menu.text);
          onClose();
        }}
        className="flex items-center gap-2 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/10 focus-visible:outline-2 focus-visible:outline-sky-400"
      >
        <Copy className="h-3.5 w-3.5 shrink-0 text-slate-400" />
        <span>Copiar selección</span>
      </button>
    </div>
  );
}
