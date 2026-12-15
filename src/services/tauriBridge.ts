import { invoke } from '@tauri-apps/api/core';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  DEFAULT_SETTINGS,
  type AppSettings,
  type AudioDeviceInfo,
  type LocalSttStatus,
  type OfflineDictStatus,
  type PaneId,
  type StatusEvent,
  type TranscriptEvent,
  type TranslationProviderKind,
  type TranslationQuery,
  type TranslationResult,
} from '../types/captions';

const STORAGE_KEY = 'terp-captions.settings.v1';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function fetchSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) return { ...DEFAULT_SETTINGS, ...JSON.parse(raw) };
    } catch {
      // ignore storage errors
    }
    return DEFAULT_SETTINGS;
  }
  return invoke<AppSettings>('get_settings');
}

export async function persistSettings(settings: AppSettings): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // ignore
    }
    return settings;
  }
  return invoke<AppSettings>('update_settings', { settings });
}

export async function fetchAudioDevices(): Promise<AudioDeviceInfo[]> {
  if (!isTauriRuntime()) {
    return [
      { id: 'default-sys', name: 'Altavoces (Predeterminado - Simulado)', kind: 'system', is_default: true },
      { id: 'default-mic', name: 'Micrófono (Predeterminado - Simulado)', kind: 'microphone', is_default: true },
    ];
  }
  return invoke<AudioDeviceInfo[]>('list_audio_devices');
}

export async function fetchLocalSttStatus(): Promise<LocalSttStatus> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      server_found: false,
      model_found: false,
      model_name: 'ggml-small-q5_1.bin',
      base_dir: '',
      available_models: [],
    };
  }
  return invoke<LocalSttStatus>('get_local_stt_status');
}

export async function activatePane(pane: PaneId): Promise<PaneId> {
  if (!isTauriRuntime()) return pane;
  return invoke<PaneId>('set_active_pane', { pane });
}

export async function togglePane(): Promise<PaneId> {
  if (!isTauriRuntime()) return 'a';
  return invoke<PaneId>('toggle_active_pane');
}

export async function startCapture(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('start_captions');
}

export async function stopCapture(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('stop_captions');
}

export async function registerHotkey(hotkey: string): Promise<string> {
  if (!isTauriRuntime()) return hotkey;
  return invoke<string>('set_hotkey', { hotkey });
}

export async function openSettingsWindow(linesA: number, linesB: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('open_settings_window', { linesA, linesB });
}

export async function fetchPaneLines(): Promise<{ a: number; b: number }> {
  if (!isTauriRuntime()) return { a: 3, b: 3 };
  const [a, b] = await invoke<[number, number]>('get_pane_lines');
  return { a, b };
}

export async function emitPaneLines(linesA: number, linesB: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await emit('pane-lines-updated', { linesA, linesB });
}

export async function subscribePaneLines(
  handler: (ev: { linesA: number; linesB: number }) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  const unlisten = await listen<{ linesA: number; linesB: number }>('pane-lines-updated', (e) =>
    handler(e.payload),
  );
  return unlisten;
}

export async function fetchOfflineDictStatus(): Promise<OfflineDictStatus> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      enEsEntries: 0,
      esEnEntries: 0,
      dictDir: '',
    };
  }
  return invoke<OfflineDictStatus>('get_offline_dict_status');
}

export async function openTranslatorWindow(
  text: string,
  sourceLang: string,
  targetLang: string,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke('open_translator_window', { text, sourceLang, targetLang });
}

export async function fetchInitialTranslationQuery(): Promise<TranslationQuery | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TranslationQuery | null>('get_initial_translation_query');
}

export async function subscribeTranslatorQuery(
  handler: (query: TranslationQuery) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  return listen<TranslationQuery>('translator-query', (e) => handler(e.payload));
}

export async function translateText(params: {
  text: string;
  sourceLang: string;
  targetLang: string;
  providerOverride?: TranslationProviderKind;
}): Promise<TranslationResult> {
  if (!isTauriRuntime()) {
    return {
      query: params.text,
      sourceLang: params.sourceLang,
      targetLang: params.targetLang,
      providerUsed: 'Preview',
      primary: [{ text: `Traducción de "${params.text}"` }],
      alternatives: [],
      suggestions: [],
    };
  }
  return invoke<TranslationResult>('translate_text', { request: params });
}

export async function closeWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  await getCurrentWindow().close();
}

export async function subscribeCaptionEvents(handlers: {
  onTranscript: (ev: TranscriptEvent) => void;
  onStatus: (ev: StatusEvent) => void;
  onActivePaneChanged: (ev: { activePane: PaneId; language: string }) => void;
  onAudioLevel: (ev: { level: number }) => void;
  onSettingsUpdated?: (settings: AppSettings) => void;
}): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }

  const unlisteners: UnlistenFn[] = await Promise.all([
    listen<TranscriptEvent>('caption-transcript', (e) => handlers.onTranscript(e.payload)),
    listen<StatusEvent>('caption-status', (e) => handlers.onStatus(e.payload)),
    listen<{ activePane: PaneId; language: string }>('active-pane-changed', (e) =>
      handlers.onActivePaneChanged(e.payload),
    ),
    listen<{ level: number }>('audio-level', (e) => handlers.onAudioLevel(e.payload)),
    listen<AppSettings>('settings-updated', (e) => handlers.onSettingsUpdated?.(e.payload)),
  ]);

  return () => {
    for (const unlisten of unlisteners) {
      unlisten();
    }
  };
}
