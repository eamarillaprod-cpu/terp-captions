# terp-captions

Software de escritorio **100% nativo en Rust** para Windows (`.exe`) — **sin WebView2, sin Electron, sin Node.js** — pensado para **subtítulos en tiempo real bilingües** (**Español LATAM `es-419`** e **Inglés `en-US`**), con diseño minimalista tipo HUD translúcido (`Always on Top`) y consumo mínimo de memoria y CPU.

## Características principales

- **Motor nativo Win32 + Direct2D / DirectWrite + DirectComposition:** Un único proceso ligero (~10–20 MB RAM, **0% CPU en reposo** gracias al bucle de mensajes orientado a eventos), sin WebView2 Runtime.
- **Modo Unificado (Detección de hablantes) y Modo 2 Paneles:**
  - **Panel único:** Detecta inglés y español automáticamente y etiqueta cada voz distinta (`Hablante 1`, `Hablante 2`, …).
  - **2 Paneles configurables:** División **Horizontal** (lado a lado) o **Vertical** (arriba/abajo), con idioma asignable por lado e intercambio rápido (`⇄`).
- **Alternancia instantánea de idioma activo:** Mediante **atajo global nativo** (`RegisterHotKey`, por defecto `Alt+Space`, funcional incluso cuando otra aplicación tiene el foco) o haciendo **clic directo** en cualquiera de los dos paneles.
- **Líneas máximas exactas según fuente y altura:** Calcula dinámicamente cuántas líneas enteras caben según el tamaño de fuente y la altura actual de la ventana, evitando renglones cortados.
- **Captura nativa de audio en Windows:** Soporta **Audio del sistema (WASAPI Loopback)** y **Micrófono**, remuestreados a PCM 16 kHz mono con buffer circular de 300 ms para no perder el inicio al cambiar de idioma.
- **Motores STT intercambiables:**
  - **Local Offline (`whisper.cpp` CUDA/CPU):** Usa modelos cuantizados (`ggml-small-q5_1.bin`, `ggml-base-q5_1.bin` o `ggml-large-v3-turbo-q5_0.bin`).
  - **Cloud Streaming (Deepgram Nova-3):** WebSocket de baja latencia con soporte para glosario de términos clave (`keyterm`).
  - **Modo Demo:** Simulación integrada para probar la interfaz sin audio ni API key.
- **Traductor integrado al hacer clic derecho:** Detección exacta de la palabra bajo el cursor con `IDWriteTextLayout::HitTestPoint`, menú contextual nativo (**Traducir** y **Copiar**), respaldado por **Diccionario Offline EN↔ES (FreeDict)** y **API Gratuita online (MyMemory)**.

## Stack tecnológico

- **100% Rust puro:** `windows` (Win32, Direct2D, DirectWrite, DirectComposition, DWM), `wasapi`, `tokio`, `tokio-tungstenite`, `reqwest`, `ort`, `rustfft`, `serde`.

## Desarrollo y compilación

> Requisitos en Windows: Rust (`stable-x86_64-pc-windows-msvc`) y Visual Studio C++ Build Tools.

```powershell
# Ejecutar pruebas unitarias
cargo test

# Ejecutar en modo desarrollo
cargo run

# Generar ejecutable Windows optimizado (.exe) en target/release/terp-captions.exe
cargo build --release
```

## Recursos locales opcionales (`%APPDATA%\terp-captions\`)

- **Motor STT local:** `%APPDATA%\terp-captions\local-stt\bin\whisper-server.exe` y modelos `.bin` en `local-stt\models\`.
- **Detector de hablantes local:** `%APPDATA%\terp-captions\local-stt\models\3dspeaker_speech_eres2net_base_sv_zh-cn_3dspeaker_16k.onnx`.
- **Diccionario offline EN↔ES:** `%APPDATA%\terp-captions\dict\en-es.json` y `es-en.json`.
