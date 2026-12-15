# terp-captions

Software de escritorio para Windows (`.exe`) pensado para **subtítulos en tiempo real bilingües** (**Español LATAM `es-419`** e **Inglés `en-US`**), con diseño minimalista tipo HUD translúcido (`Always on Top`) y alternancia instantánea entre idiomas.

## Características principales

- **Área dividida en 2 paneles configurables:** División **Horizontal** (lado a lado) o **Vertical** (arriba/abajo), con idioma asignable por lado e intercambio rápido (`⇄`).
- **Alternancia instantánea de idioma activo:** Mediante **atajo global personalizable** (por defecto `Alt+Space`, funcional incluso cuando otra aplicación tiene el foco) o haciendo **clic directo** en cualquiera de los dos paneles.
- **Líneas máximas exactas según fuente y altura:** Calcula dinámicamente con `ResizeObserver` cuántas líneas enteras caben según el tamaño de fuente y la altura actual de la ventana, evitando renglones cortados.
- **Captura nativa de audio en Windows:** Soporta **Audio del sistema (WASAPI Loopback)** y **Micrófono**, remuestreados a PCM 16 kHz mono con buffer circular de 300 ms para no perder el inicio al cambiar de idioma.
- **Motores STT intercambiables:**
  - **Local Offline (`whisper.cpp` CUDA/CPU):** Usa modelos cuantizados (`ggml-small-q5_1.bin`, `ggml-base-q5_1.bin` o `ggml-large-v3-turbo-q5_0.bin`) ejecutados en GPU NVIDIA o CPU.
  - **Cloud Streaming (Deepgram Nova-3):** WebSocket de baja latencia con soporte para glosario de términos clave (`keyterm`).
  - **Modo Demo:** Simulación integrada para probar la interfaz sin audio ni API key.
- **Traductor integrado al hacer clic derecho:** Menú contextual personalizado con **Traducir** (dirección automática según el panel) y **Copiar**, respaldado por **Diccionario Offline EN↔ES (FreeDict)** y **API Gratuita online (MyMemory)**.

## Stack tecnológico

- **Shell de escritorio y backend nativo:** Tauri v2 (Rust), `wasapi`, `window-vibrancy`, `tauri-plugin-global-shortcut`, `tokio-tungstenite`, `reqwest`.
- **Frontend:** React 19, TypeScript, Vite 6, Tailwind CSS v4, Lucide Icons, Vitest.

## Desarrollo y compilación

> Requisitos en Windows: Node.js, Rust (`stable-x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools y WebView2 Runtime.

```powershell
# Instalar dependencias frontend
npm.cmd install

# Ejecutar pruebas unitarias frontend y compilar bundle
npm.cmd test
npm.cmd run build

# Ejecutar pruebas unitarias del backend en Rust
cd src-tauri
cargo test
cd ..

# Generar ejecutable Windows (.exe) e instalador NSIS
npx.cmd tauri build
```

## Recursos locales opcionales (`%APPDATA%\terp-captions\`)

- **Motor STT local:** `%APPDATA%\terp-captions\local-stt\bin\whisper-server.exe` y modelos `.bin` en `local-stt\models\`.
- **Diccionario offline EN↔ES:** `%APPDATA%\terp-captions\dict\en-es.json` y `es-en.json`.
