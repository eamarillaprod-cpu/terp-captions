export type SplitLayout = 'horizontal' | 'vertical';
export type PaneId = 'a' | 'b';
export type AudioSourceKind = 'system' | 'microphone';
export type SttProviderKind = 'deepgram' | 'demo' | 'local';
export type TranslationProviderKind = 'offline' | 'free_api';
export type ConnectionState = 'idle' | 'connecting' | 'listening' | 'paused' | 'error';

export interface LanguageOption {
  code: string;
  shortLabel: string;
  name: string;
  accentHex: string;
  tintBg: string;
}

export const SUPPORTED_LANGUAGES: LanguageOption[] = [
  {
    code: 'es-419',
    shortLabel: 'ES',
    name: 'Español (LATAM)',
    accentHex: '#34D399',
    tintBg: 'rgba(52, 211, 153, 0.14)',
  },
  {
    code: 'en-US',
    shortLabel: 'EN',
    name: 'English (US)',
    accentHex: '#38BDF8',
    tintBg: 'rgba(56, 189, 248, 0.14)',
  },
];

export function getLanguageMeta(code: string): LanguageOption {
  return (
    SUPPORTED_LANGUAGES.find((item) => item.code === code) ?? {
      code,
      shortLabel: code.slice(0, 2).toUpperCase(),
      name: code,
      accentHex: '#A78BFA',
      tintBg: 'rgba(167, 139, 250, 0.14)',
    }
  );
}

export const FONT_OPTIONS = [
  { value: 'Segoe UI', label: 'Segoe UI (Sistema)' },
  { value: 'Inter', label: 'Inter' },
  { value: 'Atkinson Hyperlegible', label: 'Atkinson Hyperlegible' },
  { value: 'JetBrains Mono', label: 'JetBrains Mono' },
] as const;

export const LOCAL_MODEL_OPTIONS = [
  {
    value: 'ggml-small-q5_1.bin',
    label: 'Small Q5_1 — Balanceado (Recomendado · ~180 ms)',
  },
  {
    value: 'ggml-base-q5_1.bin',
    label: 'Base Q5_1 — Ultra rápido (~80 ms)',
  },
  {
    value: 'ggml-large-v3-turbo-q5_0.bin',
    label: 'Large v3 Turbo Q5_0 — Máxima precisión (Más lento en GTX 1650)',
  },
] as const;

export interface AppSettings {
  layout: SplitLayout;
  pane_a_lang: string;
  pane_b_lang: string;
  active_pane: PaneId;
  toggle_hotkey: string;
  font_size: number;
  font_family: string;
  opacity: number;
  always_on_top: boolean;
  audio_source: AudioSourceKind;
  audio_device_id: string | null;
  stt_provider: SttProviderKind;
  local_model: string;
  deepgram_api_key: string;
  keyterms: string[];
  translation_provider: TranslationProviderKind;
}

export const DEFAULT_SETTINGS: AppSettings = {
  layout: 'horizontal',
  pane_a_lang: 'es-419',
  pane_b_lang: 'en-US',
  active_pane: 'a',
  toggle_hotkey: 'Alt+Space',
  font_size: 20,
  font_family: 'Segoe UI',
  opacity: 0.86,
  always_on_top: true,
  audio_source: 'system',
  audio_device_id: null,
  stt_provider: 'local',
  local_model: 'ggml-small-q5_1.bin',
  deepgram_api_key: '',
  keyterms: [],
  translation_provider: 'offline',
};

export interface TranslationQuery {
  text: string;
  sourceLang: string;
  targetLang: string;
}

export interface TranslationEntry {
  text: string;
  pos?: string | null;
  note?: string | null;
}

export interface TranslationResult {
  query: string;
  sourceLang: string;
  targetLang: string;
  providerUsed: string;
  primary: TranslationEntry[];
  alternatives: TranslationEntry[];
  suggestions: string[];
  warning?: string | null;
}

export interface OfflineDictStatus {
  installed: boolean;
  enEsEntries: number;
  esEnEntries: number;
  dictDir: string;
}

export interface LocalSttStatus {
  installed: boolean;
  server_found: boolean;
  model_found: boolean;
  model_name: string;
  base_dir: string;
  available_models: string[];
}

export interface AudioDeviceInfo {
  id: string;
  name: string;
  kind: AudioSourceKind;
  is_default: boolean;
}

export interface TranscriptEvent {
  pane: PaneId;
  language: string;
  text: string;
  isFinal: boolean;
  speechFinal: boolean;
}

export interface StatusEvent {
  state: ConnectionState;
  message: string;
}

export interface PaneTranscriptState {
  committedLines: string[];
  interimText: string;
}
