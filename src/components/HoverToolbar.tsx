import {
  ArrowLeftRight,
  Columns2,
  GripHorizontal,
  Pause,
  Pin,
  PinOff,
  Play,
  Rows2,
  Settings,
  Trash2,
  X,
} from 'lucide-react';
import type { ConnectionState, SplitLayout } from '../types/captions';

interface HoverToolbarProps {
  visible: boolean;
  isListening: boolean;
  connectionState: ConnectionState;
  statusMessage: string;
  layout: SplitLayout;
  alwaysOnTop: boolean;
  hotkey: string;
  onTogglePlay: () => void;
  onToggleLayout: () => void;
  onSwapLanguages: () => void;
  onClear: () => void;
  onTogglePin: () => void;
  onOpenSettings: () => void;
  onCloseWindow: () => void;
}

export function HoverToolbar({
  visible,
  isListening,
  connectionState,
  statusMessage,
  layout,
  alwaysOnTop,
  hotkey,
  onTogglePlay,
  onToggleLayout,
  onSwapLanguages,
  onClear,
  onTogglePin,
  onOpenSettings,
  onCloseWindow,
}: HoverToolbarProps) {
  const isError = connectionState === 'error';

  return (
    <header
      data-tauri-drag-region
      className={[
        'flex h-8 shrink-0 items-center justify-between gap-2 border-b border-white/10 px-2.5 transition-opacity duration-150',
        visible || isError ? 'opacity-100' : 'pointer-events-none opacity-0',
      ].join(' ')}
      style={{ backgroundColor: 'rgba(10, 13, 20, 0.55)' }}
    >
      {/* Left: drag handle + compact status */}
      <div data-tauri-drag-region className="flex min-w-0 items-center gap-2">
        <span
          data-tauri-drag-region
          title="Arrastrar ventana"
          className="flex cursor-grab items-center text-slate-400 active:cursor-grabbing"
        >
          <GripHorizontal className="h-3.5 w-3.5" />
        </span>

        <span
          className={[
            'truncate text-[11px] font-medium',
            isError ? 'text-rose-300' : 'text-slate-300',
          ].join(' ')}
          title={statusMessage}
        >
          {statusMessage || (isListening ? 'Escuchando' : 'En pausa')}
        </span>

        <kbd className="hidden rounded border border-white/15 bg-white/5 px-1.5 py-0.5 text-[10px] font-medium text-slate-300 sm:inline-block">
          {hotkey}
        </kbd>
      </div>

      {/* Right: compact icon actions */}
      <div className="flex shrink-0 items-center gap-0.5">
        <ToolbarButton
          title={isListening ? 'Pausar captura' : 'Iniciar captura'}
          onClick={onTogglePlay}
          active={isListening}
        >
          {isListening ? <Pause className="h-3.5 w-3.5" /> : <Play className="h-3.5 w-3.5" />}
        </ToolbarButton>

        <ToolbarButton
          title={layout === 'horizontal' ? 'Cambiar a división vertical' : 'Cambiar a división horizontal'}
          onClick={onToggleLayout}
        >
          {layout === 'horizontal' ? (
            <Rows2 className="h-3.5 w-3.5" />
          ) : (
            <Columns2 className="h-3.5 w-3.5" />
          )}
        </ToolbarButton>

        <ToolbarButton title="Intercambiar idiomas de paneles" onClick={onSwapLanguages}>
          <ArrowLeftRight className="h-3.5 w-3.5" />
        </ToolbarButton>

        <ToolbarButton title="Limpiar subtítulos" onClick={onClear}>
          <Trash2 className="h-3.5 w-3.5" />
        </ToolbarButton>

        <ToolbarButton
          title={alwaysOnTop ? 'Fijado arriba (clic para desfijar)' : 'Fijar siempre visible'}
          onClick={onTogglePin}
          active={alwaysOnTop}
        >
          {alwaysOnTop ? <Pin className="h-3.5 w-3.5" /> : <PinOff className="h-3.5 w-3.5" />}
        </ToolbarButton>

        <ToolbarButton title="Configuración" onClick={onOpenSettings}>
          <Settings className="h-3.5 w-3.5" />
        </ToolbarButton>

        <ToolbarButton title="Cerrar" onClick={onCloseWindow} danger>
          <X className="h-3.5 w-3.5" />
        </ToolbarButton>
      </div>
    </header>
  );
}

function ToolbarButton({
  children,
  title,
  onClick,
  active = false,
  danger = false,
}: {
  children: React.ReactNode;
  title: string;
  onClick: () => void;
  active?: boolean;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      title={title}
      aria-label={title}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className={[
        'inline-flex h-6 w-6 items-center justify-center rounded-md transition-colors focus-visible:outline-2 focus-visible:outline-sky-400',
        danger
          ? 'text-slate-300 hover:bg-rose-500/25 hover:text-rose-200'
          : active
            ? 'bg-sky-400/20 text-sky-300 hover:bg-sky-400/30'
            : 'text-slate-300 hover:bg-white/10 hover:text-white',
      ].join(' ')}
    >
      {children}
    </button>
  );
}
