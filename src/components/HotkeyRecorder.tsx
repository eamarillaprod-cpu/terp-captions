import { useState } from 'react';
import { Keyboard } from 'lucide-react';

interface HotkeyRecorderProps {
  value: string;
  onChange: (nextHotkey: string) => void;
}

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta']);

function formatKeyboardEvent(e: React.KeyboardEvent): string | null {
  if (MODIFIER_KEYS.has(e.key)) {
    return null;
  }

  const parts: string[] = [];
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  if (e.metaKey) parts.push('Super');

  let keyName = e.key;
  if (e.code === 'Space' || e.key === ' ') {
    keyName = 'Space';
  } else if (keyName.length === 1) {
    keyName = keyName.toUpperCase();
  } else if (keyName.startsWith('Arrow')) {
    keyName = keyName.replace('Arrow', '');
  }

  // Require at least one modifier unless it's a Function key (F1..F12).
  const isFnKey = /^F\d{1,2}$/i.test(keyName);
  if (parts.length === 0 && !isFnKey) {
    return null;
  }

  parts.push(keyName);
  return parts.join('+');
}

export function HotkeyRecorder({ value, onChange }: HotkeyRecorderProps) {
  const [recording, setRecording] = useState(false);
  const [hint, setHint] = useState<string | null>(null);

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-2">
        <button
          type="button"
          onClick={() => {
            setRecording(true);
            setHint('Presiona la combinación deseada (ej. Alt+Space, Ctrl+Shift+L, F8)...');
          }}
          onBlur={() => {
            setRecording(false);
            setHint(null);
          }}
          onKeyDown={(e) => {
            if (!recording) return;
            e.preventDefault();
            e.stopPropagation();
            if (e.key === 'Escape') {
              setRecording(false);
              setHint(null);
              return;
            }
            const formatted = formatKeyboardEvent(e);
            if (!formatted) {
              setHint('Usa un modificador (Alt, Ctrl, Shift) + tecla, o una tecla F1–F12.');
              return;
            }
            onChange(formatted);
            setRecording(false);
            setHint(null);
          }}
          className={[
            'flex flex-1 items-center justify-between rounded-lg border px-3 py-2 text-sm transition-colors focus-visible:outline-2 focus-visible:outline-sky-400',
            recording
              ? 'border-sky-400 bg-sky-500/15 text-sky-200'
              : 'border-white/15 bg-white/5 text-slate-100 hover:border-white/25',
          ].join(' ')}
        >
          <span className="flex items-center gap-2">
            <Keyboard className="h-4 w-4 text-slate-400" />
            <span>{recording ? 'Esperando teclas...' : value}</span>
          </span>
          <span className="text-xs text-slate-400">{recording ? 'Esc para cancelar' : 'Cambiar'}</span>
        </button>
      </div>
      {hint ? <p className="m-0 text-xs text-sky-300">{hint}</p> : null}
    </div>
  );
}
