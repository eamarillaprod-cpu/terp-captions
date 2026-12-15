import { useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import type {
  AppSettings,
  AudioDeviceInfo,
  LocalSttStatus,
  OfflineDictStatus,
} from '../types/captions';
import { SettingsForm } from './SettingsForm';

interface SettingsDialogProps {
  open: boolean;
  settings: AppSettings;
  devices: AudioDeviceInfo[];
  localStatus: LocalSttStatus | null;
  dictStatus: OfflineDictStatus | null;
  currentMaxLines: { a: number; b: number };
  onClose: () => void;
  onRefreshDevices: () => void;
  onSave: (next: AppSettings) => Promise<void>;
}

export function SettingsDialog({
  open,
  settings,
  devices,
  localStatus,
  dictStatus,
  currentMaxLines,
  onClose,
  onRefreshDevices,
  onSave,
}: SettingsDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (open) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open]);

  return (
    <dialog
      ref={dialogRef}
      {...({ closedby: 'any' } as Record<string, string>)}
      aria-labelledby="settings-title"
      className="settings-dialog"
      onClose={() => {
        if (dialogRef.current) {
          dialogRef.current.returnValue = '';
        }
        onClose();
      }}
    >
      <div className="flex items-center justify-between border-b border-white/10 px-5 py-3.5">
        <h1 id="settings-title" className="m-0 text-base font-semibold text-slate-50">
          Configuración de terp-captions
        </h1>
        <form method="dialog">
          <button
            type="submit"
            aria-label="Cerrar configuración"
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-300 transition-colors hover:bg-white/10 hover:text-white focus-visible:outline-2 focus-visible:outline-sky-400"
          >
            <X className="h-4 w-4" />
          </button>
        </form>
      </div>

      <SettingsForm
        settings={settings}
        devices={devices}
        localStatus={localStatus}
        dictStatus={dictStatus}
        currentMaxLines={currentMaxLines}
        onRefreshDevices={onRefreshDevices}
        onCancel={() => dialogRef.current?.close()}
        onSave={async (next) => {
          await onSave(next);
          dialogRef.current?.close();
        }}
      />
    </dialog>
  );
}
