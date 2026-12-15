import { useCallback, useEffect, useState } from 'react';
import { CaptionPane } from './components/CaptionPane';
import { ContextMenu, type ContextMenuState } from './components/ContextMenu';
import { HoverToolbar } from './components/HoverToolbar';
import { SettingsDialog } from './components/SettingsDialog';
import {
  activatePane,
  closeWindow,
  emitPaneLines,
  fetchAudioDevices,
  fetchLocalSttStatus,
  fetchOfflineDictStatus,
  fetchSettings,
  isTauriRuntime,
  openSettingsWindow,
  openTranslatorWindow,
  persistSettings,
  startCapture,
  stopCapture,
  subscribeCaptionEvents,
} from './services/tauriBridge';
import {
  applyTranscriptEvent,
  clearTranscripts,
  INITIAL_TRANSCRIPTS,
  swapPaneTranscripts,
  type BilingualTranscripts,
} from './store/captionReducer';
import {
  DEFAULT_SETTINGS,
  type AppSettings,
  type AudioDeviceInfo,
  type ConnectionState,
  type LocalSttStatus,
  type OfflineDictStatus,
  type PaneId,
} from './types/captions';

export function App() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [transcripts, setTranscripts] = useState<BilingualTranscripts>(INITIAL_TRANSCRIPTS);
  const [connectionState, setConnectionState] = useState<ConnectionState>('idle');
  const [statusMessage, setStatusMessage] = useState<string>('Listo');
  const [audioLevel, setAudioLevel] = useState<number>(0);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [localStatus, setLocalStatus] = useState<LocalSttStatus | null>(null);
  const [dictStatus, setDictStatus] = useState<OfflineDictStatus | null>(null);
  const [isHovered, setIsHovered] = useState<boolean>(false);
  const [settingsOpen, setSettingsOpen] = useState<boolean>(false);
  const [maxLinesMap, setMaxLinesMap] = useState<{ a: number; b: number }>({ a: 3, b: 3 });
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null);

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
    let mounted = true;
    (async () => {
      const loaded = await fetchSettings();
      if (!mounted) return;
      setSettings(loaded);
      await refreshDevices();

      if (loaded.stt_provider === 'deepgram' && !loaded.deepgram_api_key.trim()) {
        setConnectionState('idle');
        setStatusMessage('Configura tu API key o usa Modo Demo');
      } else {
        try {
          await startCapture();
        } catch {
          // status event handles feedback
        }
      }
    })();

    return () => {
      mounted = false;
    };
  }, [refreshDevices]);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribeCaptionEvents({
      onTranscript: (ev) => {
        setTranscripts((prev) => applyTranscriptEvent(prev, ev));
      },
      onStatus: (ev) => {
        setConnectionState(ev.state);
        setStatusMessage(ev.message);
      },
      onActivePaneChanged: (ev) => {
        setSettings((prev) => ({ ...prev, active_pane: ev.activePane }));
      },
      onAudioLevel: (ev) => {
        setAudioLevel(ev.level);
      },
      onSettingsUpdated: (nextSettings) => {
        setSettings(nextSettings);
      },
    }).then((unlisten) => {
      cleanup = unlisten;
    });

    return () => {
      cleanup?.();
    };
  }, []);

  // Browser-only demo simulation fallback when previewed outside Tauri shell
  useEffect(() => {
    if (isTauriRuntime()) return;
    if (connectionState !== 'listening' || settings.stt_provider !== 'demo') return;

    const phrasesEs = [
      'Buenos días, ¿me confirma su fecha de nacimiento por favor?',
      'El paciente refiere dolor leve desde ayer por la tarde.',
    ];
    const phrasesEn = [
      'Good morning, could you confirm your date of birth please?',
      'The doctor confirmed the lab results look stable.',
    ];
    let step = 0;
    const timer = window.setInterval(() => {
      const pane = settings.active_pane;
      const lang = pane === 'a' ? settings.pane_a_lang : settings.pane_b_lang;
      const phrase = lang.startsWith('es')
        ? phrasesEs[step % phrasesEs.length]
        : phrasesEn[step % phrasesEn.length];
      setTranscripts((prev) =>
        applyTranscriptEvent(prev, {
          pane,
          language: lang,
          text: phrase,
          isFinal: true,
          speechFinal: true,
        }),
      );
      step += 1;
    }, 2200);
    return () => window.clearInterval(timer);
  }, [connectionState, settings]);

  const isListening = connectionState === 'listening' || connectionState === 'connecting';

  const handleActivatePane = useCallback(async (pane: PaneId) => {
    setSettings((prev) => ({ ...prev, active_pane: pane }));
    await activatePane(pane);
  }, []);

  const handleTogglePlay = useCallback(async () => {
    if (isListening) {
      await stopCapture();
      setConnectionState('paused');
      setStatusMessage('Subtítulos en pausa');
    } else {
      if (settings.stt_provider === 'deepgram' && !settings.deepgram_api_key.trim()) {
        setSettingsOpen(true);
        return;
      }
      setConnectionState('connecting');
      setStatusMessage('Conectando...');
      try {
        await startCapture();
        if (!isTauriRuntime()) {
          setConnectionState('listening');
          setStatusMessage('Modo Demo activo');
        }
      } catch {
        // handled by status event
      }
    }
  }, [isListening, settings]);

  const handleSaveSettings = useCallback(async (next: AppSettings) => {
    const saved = await persistSettings(next);
    setSettings(saved);
    if (
      saved.stt_provider === 'local' ||
      saved.stt_provider === 'demo' ||
      saved.deepgram_api_key.trim()
    ) {
      await startCapture();
    }
  }, []);

  const handleToggleLayout = useCallback(async () => {
    const next: AppSettings = {
      ...settings,
      layout: settings.layout === 'horizontal' ? 'vertical' : 'horizontal',
    };
    const saved = await persistSettings(next);
    setSettings(saved);
  }, [settings]);

  const handleSwapLanguages = useCallback(async () => {
    const next: AppSettings = {
      ...settings,
      pane_a_lang: settings.pane_b_lang,
      pane_b_lang: settings.pane_a_lang,
    };
    setTranscripts((prev) => swapPaneTranscripts(prev));
    const saved = await persistSettings(next);
    setSettings(saved);
  }, [settings]);

  const handleTogglePin = useCallback(async () => {
    const next: AppSettings = {
      ...settings,
      always_on_top: !settings.always_on_top,
    };
    const saved = await persistSettings(next);
    setSettings(saved);
  }, [settings]);

  const handleLinesCapacityChange = useCallback((pane: PaneId, maxLines: number) => {
    setMaxLinesMap((prev) => {
      if (prev[pane] === maxLines) return prev;
      const next = { ...prev, [pane]: maxLines };
      void emitPaneLines(next.a, next.b);
      return next;
    });
  }, []);

  const handlePaneContextMenu = useCallback(
    (payload: { x: number; y: number; text: string; paneId: PaneId; sourceLang: string }) => {
      const targetLang =
        payload.paneId === 'a' ? settings.pane_b_lang : settings.pane_a_lang;
      setContextMenu({
        x: payload.x,
        y: payload.y,
        text: payload.text,
        sourceLang: payload.sourceLang,
        targetLang,
      });
    },
    [settings.pane_a_lang, settings.pane_b_lang],
  );

  const isHorizontal = settings.layout === 'horizontal';

  return (
    <div
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      onContextMenu={(e) => e.preventDefault()}
      className="hud-shell flex h-screen w-screen flex-col overflow-hidden rounded-xl border border-white/15 shadow-2xl"
      style={{
        backgroundColor: `rgba(12, 15, 22, ${settings.opacity})`,
      }}
    >
      <HoverToolbar
        visible={isHovered || settingsOpen || !isListening}
        isListening={isListening}
        connectionState={connectionState}
        statusMessage={statusMessage}
        layout={settings.layout}
        alwaysOnTop={settings.always_on_top}
        hotkey={settings.toggle_hotkey}
        onTogglePlay={handleTogglePlay}
        onToggleLayout={handleToggleLayout}
        onSwapLanguages={handleSwapLanguages}
        onClear={() => setTranscripts(clearTranscripts())}
        onTogglePin={handleTogglePin}
        onOpenSettings={() => {
          if (isTauriRuntime()) {
            void openSettingsWindow(maxLinesMap.a, maxLinesMap.b);
          } else {
            refreshDevices();
            setSettingsOpen(true);
          }
        }}
        onCloseWindow={closeWindow}
      />

      <main
        className={[
          'flex min-h-0 flex-1 overflow-hidden',
          isHorizontal ? 'flex-row divide-x divide-white/12' : 'flex-col divide-y divide-white/12',
        ].join(' ')}
      >
        <CaptionPane
          paneId="a"
          languageCode={settings.pane_a_lang}
          isActive={settings.active_pane === 'a'}
          isListening={isListening}
          audioLevel={audioLevel}
          fontSize={settings.font_size}
          fontFamily={settings.font_family}
          transcript={transcripts.a}
          onActivate={handleActivatePane}
          onLinesCapacityChange={handleLinesCapacityChange}
          onTextContextMenu={handlePaneContextMenu}
        />

        <CaptionPane
          paneId="b"
          languageCode={settings.pane_b_lang}
          isActive={settings.active_pane === 'b'}
          isListening={isListening}
          audioLevel={audioLevel}
          fontSize={settings.font_size}
          fontFamily={settings.font_family}
          transcript={transcripts.b}
          onActivate={handleActivatePane}
          onLinesCapacityChange={handleLinesCapacityChange}
          onTextContextMenu={handlePaneContextMenu}
        />
      </main>

      <ContextMenu
        menu={contextMenu}
        onClose={() => setContextMenu(null)}
        onTranslate={(m) => {
          void openTranslatorWindow(m.text, m.sourceLang, m.targetLang);
        }}
        onCopy={(text) => {
          void navigator.clipboard?.writeText(text);
        }}
      />

      <SettingsDialog
        open={settingsOpen}
        settings={settings}
        devices={devices}
        localStatus={localStatus}
        dictStatus={dictStatus}
        currentMaxLines={maxLinesMap}
        onClose={() => setSettingsOpen(false)}
        onRefreshDevices={refreshDevices}
        onSave={handleSaveSettings}
      />
    </div>
  );
}

export default App;
