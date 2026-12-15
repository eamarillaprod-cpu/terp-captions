import { useCallback, useEffect, useState } from 'react';
import {
  closeWindow,
  fetchAudioDevices,
  fetchLocalSttStatus,
  fetchOfflineDictStatus,
  fetchPaneLines,
  fetchSettings,
  persistSettings,
  startCapture,
  subscribePaneLines,
} from '../services/tauriBridge';
import {
  DEFAULT_SETTINGS,
  type AppSettings,
  type AudioDeviceInfo,
  type LocalSttStatus,
  type OfflineDictStatus,
} from '../types/captions';
import { SettingsForm } from './SettingsForm';

export function SettingsWindow() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [localStatus, setLocalStatus] = useState<LocalSttStatus | null>(null);
  const [dictStatus, setDictStatus] = useState<OfflineDictStatus | null>(null);
  const [maxLines, setMaxLines] = useState<{ a: number; b: number }>({ a: 3, b: 3 });

  const refreshDevices = useCallback(async () => {
    try {
      const [list, loc, dict] = await Promise.all([
        fetchAudioDevices(),
        fetchLocalSttStatus(),
        fetchOfflineDictStatus(),
      ]);
      setDevices(list);
      setLocalStatus(loc);
      setDictStatus(dict);
    } catch {
      // non-fatal
    }
  }, []);

  useEffect(() => {
    (async () => {
      const [loaded, lines] = await Promise.all([fetchSettings(), fetchPaneLines()]);
      setSettings(loaded);
      setMaxLines(lines);
      await refreshDevices();
    })();
  }, [refreshDevices]);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribePaneLines((ev) => {
      setMaxLines({ a: ev.linesA, b: ev.linesB });
    }).then((unlisten) => {
      cleanup = unlisten;
    });
    return () => {
      cleanup?.();
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        closeWindow();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const handleSave = useCallback(async (next: AppSettings) => {
    await persistSettings(next);
    if (
      next.stt_provider === 'local' ||
      next.stt_provider === 'demo' ||
      next.deepgram_api_key.trim()
    ) {
      await startCapture();
    }
    await closeWindow();
  }, []);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#0f131c] text-slate-50">
      <div className="border-b border-white/10 px-5 py-3.5">
        <h1 className="m-0 text-base font-semibold text-slate-50">
          Configuración de terp-captions
        </h1>
      </div>

      <SettingsForm
        settings={settings}
        devices={devices}
        localStatus={localStatus}
        dictStatus={dictStatus}
        currentMaxLines={maxLines}
        onRefreshDevices={refreshDevices}
        onCancel={closeWindow}
        onSave={handleSave}
      />
    </div>
  );
}
