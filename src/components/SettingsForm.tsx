import { useEffect, useState } from 'react';
import { ArrowLeftRight, Eye, EyeOff, RefreshCw } from 'lucide-react';
import {
  FONT_OPTIONS,
  LOCAL_MODEL_OPTIONS,
  SUPPORTED_LANGUAGES,
  type AppSettings,
  type AudioDeviceInfo,
  type LocalSttStatus,
  type OfflineDictStatus,
  type SttProviderKind,
  type TranslationProviderKind,
} from '../types/captions';
import { HotkeyRecorder } from './HotkeyRecorder';

interface SettingsFormProps {
  settings: AppSettings;
  devices: AudioDeviceInfo[];
  localStatus: LocalSttStatus | null;
  dictStatus: OfflineDictStatus | null;
  currentMaxLines: { a: number; b: number };
  onRefreshDevices: () => void;
  onCancel: () => void;
  onSave: (next: AppSettings) => Promise<void>;
}

export function SettingsForm({
  settings,
  devices,
  localStatus,
  dictStatus,
  currentMaxLines,
  onRefreshDevices,
  onCancel,
  onSave,
}: SettingsFormProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [keytermsText, setKeytermsText] = useState(settings.keyterms.join('\n'));
  const [showKey, setShowKey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    setDraft(settings);
    setKeytermsText(settings.keyterms.join('\n'));
    setErrorMsg(null);
  }, [settings]);

  const filteredDevices = devices.filter((d) => d.kind === draft.audio_source);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setErrorMsg(null);
    try {
      const parsedTerms = keytermsText
        .split('\n')
        .map((t) => t.trim())
        .filter(Boolean);
      await onSave({
        ...draft,
        keyterms: parsedTerms,
      });
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      onSubmit={handleSubmit}
      className="thin-scroll flex flex-1 flex-col gap-5 overflow-y-auto px-5 py-4 text-sm"
    >
      {/* 1. Idiomas y distribución */}
      <section className="flex flex-col gap-3">
        <h2 className="m-0 text-xs font-semibold tracking-wider text-slate-400 uppercase">
          Idiomas y Distribución
        </h2>

        <div className="grid grid-cols-[1fr_auto_1fr] items-end gap-2">
          <label className="flex flex-col gap-1">
            <span className="text-xs text-slate-300">Panel 1 (Izq / Arriba)</span>
            <select
              autoFocus
              value={draft.pane_a_lang}
              onChange={(e) => setDraft({ ...draft, pane_a_lang: e.target.value })}
              className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100 focus-visible:outline-2 focus-visible:outline-sky-400"
            >
              {SUPPORTED_LANGUAGES.map((lang) => (
                <option key={lang.code} value={lang.code}>
                  {lang.name}
                </option>
              ))}
            </select>
          </label>

          <button
            type="button"
            title="Intercambiar lados"
            aria-label="Intercambiar idiomas entre paneles"
            onClick={() =>
              setDraft({
                ...draft,
                pane_a_lang: draft.pane_b_lang,
                pane_b_lang: draft.pane_a_lang,
              })
            }
            className="mb-0.5 inline-flex h-9 w-9 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-slate-200 hover:bg-white/10"
          >
            <ArrowLeftRight className="h-4 w-4" />
          </button>

          <label className="flex flex-col gap-1">
            <span className="text-xs text-slate-300">Panel 2 (Der / Abajo)</span>
            <select
              value={draft.pane_b_lang}
              onChange={(e) => setDraft({ ...draft, pane_b_lang: e.target.value })}
              className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100 focus-visible:outline-2 focus-visible:outline-sky-400"
            >
              {SUPPORTED_LANGUAGES.map((lang) => (
                <option key={lang.code} value={lang.code}>
                  {lang.name}
                </option>
              ))}
            </select>
          </label>
        </div>

        <div className="grid grid-cols-2 gap-2">
          {(['horizontal', 'vertical'] as const).map((mode) => (
            <button
              key={mode}
              type="button"
              onClick={() => setDraft({ ...draft, layout: mode })}
              className={[
                'rounded-lg border px-3 py-2 text-xs font-medium transition-colors',
                draft.layout === mode
                  ? 'border-sky-400/70 bg-sky-500/15 text-sky-200'
                  : 'border-white/15 bg-white/5 text-slate-300 hover:bg-white/10',
              ].join(' ')}
            >
              {mode === 'horizontal'
                ? 'División Horizontal (lado a lado)'
                : 'División Vertical (arriba / abajo)'}
            </button>
          ))}
        </div>
      </section>

      {/* 2. Atajo global */}
      <section className="flex flex-col gap-2">
        <h2 className="m-0 text-xs font-semibold tracking-wider text-slate-400 uppercase">
          Atajo Global para Alternar Idioma
        </h2>
        <HotkeyRecorder
          value={draft.toggle_hotkey}
          onChange={(next) => setDraft({ ...draft, toggle_hotkey: next })}
        />
        <p className="m-0 text-xs text-slate-400">
          Funciona incluso cuando estás usando otra aplicación. También puedes hacer clic directo en cualquier panel.
        </p>
      </section>

      {/* 3. Tipografía y ventana */}
      <section className="flex flex-col gap-3">
        <h2 className="m-0 text-xs font-semibold tracking-wider text-slate-400 uppercase">
          Tipografía y Ventana
        </h2>

        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="flex items-center justify-between text-xs text-slate-300">
              <span>Tamaño de fuente</span>
              <span className="font-mono text-sky-300">
                {draft.font_size}px · {currentMaxLines.a} líns
              </span>
            </span>
            <input
              type="range"
              min={12}
              max={48}
              step={1}
              value={draft.font_size}
              onChange={(e) => setDraft({ ...draft, font_size: Number(e.target.value) })}
              className="w-full"
            />
          </label>

          <label className="flex flex-col gap-1">
            <span className="flex items-center justify-between text-xs text-slate-300">
              <span>Opacidad del fondo</span>
              <span className="font-mono text-sky-300">{Math.round(draft.opacity * 100)}%</span>
            </span>
            <input
              type="range"
              min={55}
              max={100}
              step={1}
              value={Math.round(draft.opacity * 100)}
              onChange={(e) => setDraft({ ...draft, opacity: Number(e.target.value) / 100 })}
              className="w-full"
            />
          </label>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-xs text-slate-300">Tipografía</span>
            <select
              value={draft.font_family}
              onChange={(e) => setDraft({ ...draft, font_family: e.target.value })}
              className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100"
            >
              {FONT_OPTIONS.map((f) => (
                <option key={f.value} value={f.value}>
                  {f.label}
                </option>
              ))}
            </select>
          </label>

          <label className="flex items-center gap-2.5 self-end rounded-lg border border-white/10 bg-white/5 px-3 py-2">
            <input
              type="checkbox"
              checked={draft.always_on_top}
              onChange={(e) => setDraft({ ...draft, always_on_top: e.target.checked })}
              className="h-4 w-4"
            />
            <span className="text-xs text-slate-200">Siempre visible (Always on Top)</span>
          </label>
        </div>
      </section>

      {/* 4. Audio y Motor STT */}
      <section className="flex flex-col gap-3">
        <h2 className="m-0 text-xs font-semibold tracking-wider text-slate-400 uppercase">
          Audio y Motor de Transcripción (STT)
        </h2>

        <div className="grid grid-cols-2 gap-2">
          {(
            [
              { id: 'system', label: 'Audio del sistema (Loopback)' },
              { id: 'microphone', label: 'Micrófono' },
            ] as const
          ).map((src) => (
            <button
              key={src.id}
              type="button"
              onClick={() => setDraft({ ...draft, audio_source: src.id, audio_device_id: null })}
              className={[
                'rounded-lg border px-3 py-2 text-xs font-medium transition-colors',
                draft.audio_source === src.id
                  ? 'border-sky-400/70 bg-sky-500/15 text-sky-200'
                  : 'border-white/15 bg-white/5 text-slate-300 hover:bg-white/10',
              ].join(' ')}
            >
              {src.label}
            </button>
          ))}
        </div>

        <div className="flex items-end gap-2">
          <label className="flex flex-1 flex-col gap-1">
            <span className="text-xs text-slate-300">Dispositivo</span>
            <select
              value={draft.audio_device_id ?? ''}
              onChange={(e) => setDraft({ ...draft, audio_device_id: e.target.value || null })}
              className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100"
            >
              <option value="">Predeterminado de Windows</option>
              {filteredDevices.map((dev) => (
                <option key={dev.id} value={dev.id}>
                  {dev.name} {dev.is_default ? '(Predeterminado)' : ''}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            onClick={onRefreshDevices}
            title="Actualizar dispositivos"
            aria-label="Actualizar lista de dispositivos"
            className="inline-flex h-9 w-9 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-slate-200 hover:bg-white/10"
          >
            <RefreshCw className="h-4 w-4" />
          </button>
        </div>

        <label className="flex flex-col gap-1">
          <span className="text-xs text-slate-300">Proveedor STT</span>
          <select
            value={draft.stt_provider}
            onChange={(e) =>
              setDraft({ ...draft, stt_provider: e.target.value as SttProviderKind })
            }
            className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100"
          >
            <option value="local">Local Offline — Whisper GPU/CPU</option>
            <option value="deepgram">Deepgram Nova-3 (Streaming Cloud — Máxima precisión)</option>
            <option value="demo">Modo Demo / Simulación (Sin API key)</option>
          </select>
        </label>

        {draft.stt_provider === 'local' ? (
          <>
            <label className="flex flex-col gap-1">
              <span className="text-xs text-slate-300">Modelo Local (Velocidad vs. Precisión)</span>
              <select
                value={draft.local_model}
                onChange={(e) => setDraft({ ...draft, local_model: e.target.value })}
                className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100"
              >
                {LOCAL_MODEL_OPTIONS.map((m) => (
                  <option key={m.value} value={m.value}>
                    {m.label}
                  </option>
                ))}
              </select>
            </label>

            {localStatus ? (
              <div
                className={[
                  'rounded-lg border px-3 py-2 text-xs',
                  localStatus.server_found &&
                  (localStatus.available_models.includes(draft.local_model) ||
                    localStatus.model_found)
                    ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-200'
                    : 'border-amber-500/35 bg-amber-500/10 text-amber-200',
                ].join(' ')}
              >
                <div className="font-medium">
                  {localStatus.server_found &&
                  (localStatus.available_models.includes(draft.local_model) ||
                    localStatus.model_found)
                    ? `Motor local listo (${draft.local_model})`
                    : `Falta el modelo ${draft.local_model} en la carpeta local`}
                </div>
                {localStatus.base_dir ? (
                  <div className="mt-0.5 truncate text-[11px] opacity-80" title={localStatus.base_dir}>
                    Ruta: {localStatus.base_dir}
                  </div>
                ) : null}
              </div>
            ) : null}
          </>
        ) : null}

        {draft.stt_provider === 'deepgram' ? (
          <label className="flex flex-col gap-1">
            <span className="text-xs text-slate-300">Deepgram API Key</span>
            <div className="flex items-center gap-2">
              <input
                type={showKey ? 'text' : 'password'}
                value={draft.deepgram_api_key}
                onChange={(e) => setDraft({ ...draft, deepgram_api_key: e.target.value })}
                placeholder="dg_xxxxxxxxxxxxxxxxxxxxxxxx"
                className="flex-1 rounded-lg border border-white/15 bg-slate-900 px-3 py-2 text-slate-100 placeholder:text-slate-500"
              />
              <button
                type="button"
                onClick={() => setShowKey((s) => !s)}
                aria-label={showKey ? 'Ocultar API key' : 'Mostrar API key'}
                className="inline-flex h-9 w-9 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-slate-200 hover:bg-white/10"
              >
                {showKey ? <EyeOff className="h-4 w-4" /> : <Eye className="h-4 w-4" />}
              </button>
            </div>
          </label>
        ) : null}

        {draft.stt_provider === 'deepgram' || draft.stt_provider === 'local' ? (
          <label className="flex flex-col gap-1">
            <span className="text-xs text-slate-300">
              Glosario / Términos clave (uno por línea, mejora precisión en nombres y jerga)
            </span>
            <textarea
              rows={3}
              value={keytermsText}
              onChange={(e) => setKeytermsText(e.target.value)}
              placeholder={'Ej.\necografía\nhipertensión\nDr. Martínez'}
              className="rounded-lg border border-white/15 bg-slate-900 px-3 py-2 text-xs text-slate-100 placeholder:text-slate-500"
            />
          </label>
        ) : null}
      </section>

      {/* 5. Traducción rápida (Clic derecho) */}
      <section className="flex flex-col gap-3">
        <h2 className="m-0 text-xs font-semibold tracking-wider text-slate-400 uppercase">
          Traducción (Clic derecho en texto)
        </h2>

        <label className="flex flex-col gap-1">
          <span className="text-xs text-slate-300">Motor de traducción</span>
          <select
            value={draft.translation_provider}
            onChange={(e) =>
              setDraft({
                ...draft,
                translation_provider: e.target.value as TranslationProviderKind,
              })
            }
            className="rounded-lg border border-white/15 bg-slate-900 px-2.5 py-2 text-slate-100"
          >
            <option value="offline">Diccionario Offline EN↔ES (Instantáneo, sin internet)</option>
            <option value="free_api">API Gratuita online (MyMemory — Sin API key)</option>
          </select>
        </label>

        {draft.translation_provider === 'offline' && dictStatus ? (
          <div
            className={[
              'rounded-lg border px-3 py-2 text-xs',
              dictStatus.installed
                ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-200'
                : 'border-amber-500/35 bg-amber-500/10 text-amber-200',
            ].join(' ')}
          >
            <div className="font-medium">
              {dictStatus.installed
                ? `Diccionario offline listo (${dictStatus.enEsEntries.toLocaleString()} EN→ES · ${dictStatus.esEnEntries.toLocaleString()} ES→EN)`
                : 'No se encontró el diccionario offline en AppData'}
            </div>
            {dictStatus.dictDir ? (
              <div className="mt-0.5 truncate text-[11px] opacity-80" title={dictStatus.dictDir}>
                Ruta: {dictStatus.dictDir}
              </div>
            ) : null}
          </div>
        ) : null}
      </section>

      {errorMsg ? (
        <div className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-2 text-xs text-rose-200">
          {errorMsg}
        </div>
      ) : null}

      <div className="mt-auto flex items-center justify-end gap-2 border-t border-white/10 pt-3">
        <button
          type="button"
          onClick={onCancel}
          className="rounded-lg border border-white/15 bg-white/5 px-4 py-2 text-xs font-medium text-slate-200 hover:bg-white/10"
        >
          Cancelar
        </button>
        <button
          type="submit"
          disabled={saving}
          className="rounded-lg bg-sky-500 px-4 py-2 text-xs font-semibold text-slate-950 transition-colors hover:bg-sky-400 disabled:opacity-50"
        >
          {saving ? 'Guardando...' : 'Guardar cambios'}
        </button>
      </div>
    </form>
  );
}
