import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { getCurrentWindow } from '@tauri-apps/api/window';
import App from './App';
import { SettingsWindow } from './components/SettingsWindow';
import { TranslatorWindow } from './components/TranslatorWindow';
import { isTauriRuntime } from './services/tauriBridge';
import './styles/index.css';

type ViewMode = 'main' | 'settings' | 'translator';

function resolveViewMode(): ViewMode {
  const param = new URLSearchParams(window.location.search).get('view');
  if (param === 'settings' || param === 'translator') {
    return param;
  }
  if (isTauriRuntime()) {
    try {
      const label = getCurrentWindow().label;
      if (label === 'settings' || label === 'translator') {
        return label;
      }
    } catch {
      // fallback to main
    }
  }
  return 'main';
}

const mode = resolveViewMode();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {mode === 'settings' ? (
      <SettingsWindow />
    ) : mode === 'translator' ? (
      <TranslatorWindow />
    ) : (
      <App />
    )}
  </StrictMode>,
);
