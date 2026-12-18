use crate::audio::wasapi_capture::list_audio_devices;
use crate::audio::AudioDeviceInfo;
use crate::config::{
    save_settings, AppSettings, AudioSourceKind, CaptionMode, SplitLayout, SttProviderKind,
    TranslationProviderKind,
};
use crate::events::AppEvent;
use crate::hotkeys::format_vk_hotkey;
use crate::state::{
    get_language_meta, Rgba, FONT_OPTIONS, LOCAL_MODEL_OPTIONS, SUPPORTED_LANGUAGES,
};
use crate::stt::diarizer::get_diarizer_status;
use crate::stt::local_whisper::get_local_stt_status;
use crate::ui::d2d::{color_f, rect_f};
use crate::ui::hud_window::AppShared;
use crate::ui::{enable_dark_titlebar, to_wide, window_dpi};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D_SIZE_U};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory1, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint,
    InvalidateRect, SetBkColor, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::EM_SETPASSWORDCHAR;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetClientRect, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    LoadCursorW, MessageBoxW, MoveWindow, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, TrackPopupMenuEx, CS_HREDRAW, CS_VREDRAW,
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, ES_WANTRETURN, GWLP_USERDATA,
    HMENU, IDC_ARROW, MB_ICONERROR, MB_OK, MF_CHECKED, MF_STRING, MF_UNCHECKED, SM_CXSCREEN,
    SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN,
    WM_CLOSE, WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows_numerics::Vector2;

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);

const ID_DEEPGRAM_EDIT: usize = 3001;
const ID_KEYTERMS_EDIT: usize = 3002;

const FOOTER_H: f32 = 58.0;

// Palette matching the dark HUD
const BG_MAIN: Rgba = Rgba::from_rgb(15, 19, 28, 1.0);
const BG_CARD: Rgba = Rgba::from_rgb(22, 28, 41, 1.0);
const BG_INPUT: Rgba = Rgba::from_rgb(18, 23, 34, 1.0);
const BG_HOVER: Rgba = Rgba::from_rgb(33, 42, 60, 1.0);
const BORDER_SUBTLE: Rgba = Rgba::from_rgb(255, 255, 255, 0.10);
const BORDER_INPUT: Rgba = Rgba::from_rgb(255, 255, 255, 0.16);
const TEXT_PRIMARY: Rgba = Rgba::from_rgb(241, 245, 249, 1.0);
const TEXT_SECONDARY: Rgba = Rgba::from_rgb(203, 213, 225, 0.92);
const TEXT_MUTED: Rgba = Rgba::from_rgb(148, 163, 184, 0.90);
const SKY_ACCENT: Rgba = Rgba::from_rgb(56, 189, 248, 1.0);
const SKY_BG: Rgba = Rgba::from_rgb(56, 189, 248, 0.16);
const SKY_BORDER: Rgba = Rgba::from_rgb(56, 189, 248, 0.60);
const SKY_TEXT: Rgba = Rgba::from_rgb(186, 230, 253, 1.0);
const EMERALD_BG: Rgba = Rgba::from_rgb(16, 185, 129, 0.12);
const EMERALD_BORDER: Rgba = Rgba::from_rgb(16, 185, 129, 0.40);
const EMERALD_TEXT: Rgba = Rgba::from_rgb(167, 243, 208, 1.0);
const AMBER_BG: Rgba = Rgba::from_rgb(245, 158, 11, 0.12);
const AMBER_BORDER: Rgba = Rgba::from_rgb(245, 158, 11, 0.40);
const AMBER_TEXT: Rgba = Rgba::from_rgb(253, 230, 138, 1.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlId {
    ModeUnified,
    ModeBilingual,
    DiarSlider,
    PaneADropdown,
    SwapLangsBtn,
    PaneBDropdown,
    LayoutHorizontal,
    LayoutVertical,
    HotkeyRecordBtn,
    FontSizeSlider,
    OpacitySlider,
    FontFamilyDropdown,
    AlwaysOnTopCheck,
    AudioSystem,
    AudioMic,
    DeviceDropdown,
    RefreshDevicesBtn,
    SttProviderDropdown,
    LocalModelDropdown,
    ShowKeyBtn,
    TransProviderDropdown,
    CancelBtn,
    SaveBtn,
}

#[derive(Clone, Copy)]
struct HitRegion {
    id: ControlId,
    rect: D2D_RECT_F,
    in_footer: bool,
}

struct SettingsD2d {
    _factory: ID2D1Factory1,
    rt: ID2D1HwndRenderTarget,
    dwrite: IDWriteFactory,
}

impl SettingsD2d {
    fn new(hwnd: HWND, w_px: u32, h_px: u32, dpi: f32) -> Result<Self, String> {
        let factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?
        };
        let dwrite: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?
        };
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: w_px.max(1),
                height: h_px.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = unsafe {
            factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("CreateHwndRenderTarget: {e}"))?
        };
        Ok(Self {
            _factory: factory,
            rt,
            dwrite,
        })
    }

    fn resize(&self, w_px: u32, h_px: u32, dpi: f32) {
        unsafe {
            let _ = self.rt.Resize(&D2D_SIZE_U {
                width: w_px.max(1),
                height: h_px.max(1),
            });
            self.rt.SetDpi(dpi, dpi);
        }
    }

    fn brush(&self, c: Rgba) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.rt.CreateSolidColorBrush(&color_f(c), None).ok() }
    }

    fn fill_rect(&self, r: D2D_RECT_F, c: Rgba) {
        if let Some(b) = self.brush(c) {
            unsafe {
                self.rt.FillRectangle(&r, &b);
            }
        }
    }

    fn fill_round(&self, r: D2D_RECT_F, rad: f32, c: Rgba) {
        if let Some(b) = self.brush(c) {
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: rad,
                radiusY: rad,
            };
            unsafe {
                self.rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    fn stroke_round(&self, r: D2D_RECT_F, rad: f32, c: Rgba, width: f32) {
        if let Some(b) = self.brush(c) {
            let rr = D2D1_ROUNDED_RECT {
                rect: r,
                radiusX: rad,
                radiusY: rad,
            };
            unsafe {
                self.rt.DrawRoundedRectangle(&rr, &b, width, None);
            }
        }
    }

    fn fill_circle(&self, cx: f32, cy: f32, rad: f32, c: Rgba) {
        if let Some(b) = self.brush(c) {
            let el = D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: rad,
                radiusY: rad,
            };
            unsafe {
                self.rt.FillEllipse(&el, &b);
            }
        }
    }

    fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: Rgba, w: f32) {
        if let Some(b) = self.brush(c) {
            unsafe {
                self.rt
                    .DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 }, &b, w, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        r: D2D_RECT_F,
        color: Rgba,
        h_align: DWRITE_TEXT_ALIGNMENT,
        v_align: DWRITE_PARAGRAPH_ALIGNMENT,
    ) {
        let fam = to_wide("Segoe UI");
        let loc = to_wide("es-419");
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let Ok(fmt) = (unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(loc.as_ptr()),
            )
        }) else {
            return;
        };
        unsafe {
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = fmt.SetTextAlignment(h_align);
            let _ = fmt.SetParagraphAlignment(v_align);
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(
                &wide,
                &fmt,
                &r,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_text_medium(
        &self,
        text: &str,
        size: f32,
        r: D2D_RECT_F,
        color: Rgba,
        h_align: DWRITE_TEXT_ALIGNMENT,
    ) {
        let fam = to_wide("Segoe UI");
        let loc = to_wide("es-419");
        let Ok(fmt) = (unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(fam.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(loc.as_ptr()),
            )
        }) else {
            return;
        };
        unsafe {
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = fmt.SetTextAlignment(h_align);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        let Some(brush) = self.brush(color) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(
                &wide,
                &fmt,
                &r,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
}

struct SettingsState {
    hwnd: HWND,
    shared: Arc<AppShared>,
    d2d: Option<SettingsD2d>,
    draft: AppSettings,
    devices: Vec<AudioDeviceInfo>,
    max_lines: (u32, u32),
    recording_hotkey: bool,
    show_key: bool,
    scroll_y: f32,
    content_height: f32,
    hovered: Option<ControlId>,
    dragging_slider: Option<(ControlId, D2D_RECT_F)>,
    hits: Vec<HitRegion>,
    edit_brush: HBRUSH,
    edit_font: HFONT,
    deepgram_edit: HWND,
    keyterms_edit: HWND,
}

impl SettingsState {
    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn client_dip_size(&self) -> (f32, f32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let scale = window_dpi(self.hwnd) / 96.0;
        (
            ((rc.right - rc.left).max(1) as f32) / scale,
            ((rc.bottom - rc.top).max(1) as f32) / scale,
        )
    }

    fn ensure_d2d(&mut self) -> bool {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let w = (rc.right - rc.left).max(1) as u32;
        let h = (rc.bottom - rc.top).max(1) as u32;
        let dpi = window_dpi(self.hwnd);
        if self.d2d.is_none() {
            self.d2d = SettingsD2d::new(self.hwnd, w, h, dpi).ok();
        } else if let Some(d) = &self.d2d {
            d.resize(w, h, dpi);
        }
        self.d2d.is_some()
    }

    fn filtered_devices(&self) -> Vec<&AudioDeviceInfo> {
        self.devices
            .iter()
            .filter(|d| d.kind == self.draft.audio_source)
            .collect()
    }

    fn update_slider_from_x(&mut self, id: ControlId, track: D2D_RECT_F, x_dip: f32) {
        let t = ((x_dip - track.left) / (track.right - track.left).max(1.0)).clamp(0.0, 1.0);
        match id {
            ControlId::DiarSlider => {
                let pct = (40.0 + t * 35.0).round();
                self.draft.diarization_threshold = (pct / 100.0).clamp(0.40, 0.75);
            }
            ControlId::FontSizeSlider => {
                self.draft.font_size = (12.0 + t * 36.0).round().clamp(12.0, 48.0) as u32;
            }
            ControlId::OpacitySlider => {
                let pct = (55.0 + t * 45.0).round();
                self.draft.opacity = (pct / 100.0).clamp(0.55, 1.0);
            }
            _ => {}
        }
        self.invalidate();
    }

    fn open_dropdown_menu(&mut self, id: ControlId, anchor: D2D_RECT_F) {
        let scale = window_dpi(self.hwnd) / 96.0;
        let mut pt = POINT {
            x: (anchor.left * scale).round() as i32,
            y: (anchor.bottom * scale).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut pt);
        }

        let items: Vec<(String, bool)> = match id {
            ControlId::PaneADropdown => SUPPORTED_LANGUAGES
                .iter()
                .map(|l| (l.name.to_string(), l.code == self.draft.pane_a_lang))
                .collect(),
            ControlId::PaneBDropdown => SUPPORTED_LANGUAGES
                .iter()
                .map(|l| (l.name.to_string(), l.code == self.draft.pane_b_lang))
                .collect(),
            ControlId::FontFamilyDropdown => FONT_OPTIONS
                .iter()
                .map(|(v, lbl)| (lbl.to_string(), *v == self.draft.font_family))
                .collect(),
            ControlId::DeviceDropdown => {
                let mut list = vec![(
                    "Predeterminado de Windows".to_string(),
                    self.draft.audio_device_id.is_none(),
                )];
                for d in self.filtered_devices() {
                    let lbl = if d.is_default {
                        format!("{} (Predeterminado)", d.name)
                    } else {
                        d.name.clone()
                    };
                    let sel = self.draft.audio_device_id.as_deref() == Some(d.id.as_str());
                    list.push((lbl, sel));
                }
                list
            }
            ControlId::SttProviderDropdown => vec![
                (
                    "Local Offline — Whisper GPU/CPU".to_string(),
                    self.draft.stt_provider == SttProviderKind::Local,
                ),
                (
                    "Deepgram Nova-3 (Streaming Cloud)".to_string(),
                    self.draft.stt_provider == SttProviderKind::Deepgram,
                ),
                (
                    "Modo Demo / Simulación (Sin API key)".to_string(),
                    self.draft.stt_provider == SttProviderKind::Demo,
                ),
            ],
            ControlId::LocalModelDropdown => LOCAL_MODEL_OPTIONS
                .iter()
                .map(|(v, lbl)| (lbl.to_string(), *v == self.draft.local_model))
                .collect(),
            ControlId::TransProviderDropdown => vec![
                (
                    "Diccionario Offline EN↔ES (Instantáneo, sin internet)".to_string(),
                    self.draft.translation_provider == TranslationProviderKind::Offline,
                ),
                (
                    "API Gratuita online (MyMemory — Sin API key)".to_string(),
                    self.draft.translation_provider == TranslationProviderKind::FreeApi,
                ),
            ],
            _ => return,
        };

        let chosen = unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            for (idx, (label, checked)) in items.iter().enumerate() {
                let w = to_wide(label);
                let flags = MF_STRING | if *checked { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(hmenu, flags, idx + 1, PCWSTR(w.as_ptr()));
            }
            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);
            if cmd.0 > 0 {
                Some((cmd.0 - 1) as usize)
            } else {
                None
            }
        };

        let Some(idx) = chosen else {
            return;
        };

        match id {
            ControlId::PaneADropdown => {
                if let Some(l) = SUPPORTED_LANGUAGES.get(idx) {
                    self.draft.pane_a_lang = l.code.to_string();
                }
            }
            ControlId::PaneBDropdown => {
                if let Some(l) = SUPPORTED_LANGUAGES.get(idx) {
                    self.draft.pane_b_lang = l.code.to_string();
                }
            }
            ControlId::FontFamilyDropdown => {
                if let Some((v, _)) = FONT_OPTIONS.get(idx) {
                    self.draft.font_family = (*v).to_string();
                }
            }
            ControlId::DeviceDropdown => {
                if idx == 0 {
                    self.draft.audio_device_id = None;
                } else {
                    let dev_id = self
                        .filtered_devices()
                        .get(idx - 1)
                        .map(|d| d.id.clone());
                    self.draft.audio_device_id = dev_id;
                }
            }
            ControlId::SttProviderDropdown => {
                self.draft.stt_provider = match idx {
                    0 => SttProviderKind::Local,
                    1 => SttProviderKind::Deepgram,
                    _ => SttProviderKind::Demo,
                };
            }
            ControlId::LocalModelDropdown => {
                if let Some((v, _)) = LOCAL_MODEL_OPTIONS.get(idx) {
                    self.draft.local_model = (*v).to_string();
                }
            }
            ControlId::TransProviderDropdown => {
                self.draft.translation_provider = if idx == 0 {
                    TranslationProviderKind::Offline
                } else {
                    TranslationProviderKind::FreeApi
                };
            }
            _ => {}
        }
        self.invalidate();
    }

    fn handle_click(&mut self, id: ControlId, rect: D2D_RECT_F) {
        if id != ControlId::HotkeyRecordBtn && self.recording_hotkey {
            self.recording_hotkey = false;
        }
        match id {
            ControlId::ModeUnified => {
                self.draft.caption_mode = CaptionMode::Unified;
                self.invalidate();
            }
            ControlId::ModeBilingual => {
                self.draft.caption_mode = CaptionMode::Bilingual;
                self.invalidate();
            }
            ControlId::SwapLangsBtn => {
                std::mem::swap(&mut self.draft.pane_a_lang, &mut self.draft.pane_b_lang);
                self.invalidate();
            }
            ControlId::LayoutHorizontal => {
                self.draft.layout = SplitLayout::Horizontal;
                self.invalidate();
            }
            ControlId::LayoutVertical => {
                self.draft.layout = SplitLayout::Vertical;
                self.invalidate();
            }
            ControlId::HotkeyRecordBtn => {
                self.recording_hotkey = !self.recording_hotkey;
                if self.recording_hotkey {
                    unsafe {
                        let _ = SetFocus(Some(self.hwnd));
                    }
                }
                self.invalidate();
            }
            ControlId::AlwaysOnTopCheck => {
                self.draft.always_on_top = !self.draft.always_on_top;
                self.invalidate();
            }
            ControlId::AudioSystem => {
                self.draft.audio_source = AudioSourceKind::System;
                self.draft.audio_device_id = None;
                self.invalidate();
            }
            ControlId::AudioMic => {
                self.draft.audio_source = AudioSourceKind::Microphone;
                self.draft.audio_device_id = None;
                self.invalidate();
            }
            ControlId::RefreshDevicesBtn => {
                self.devices = list_audio_devices().unwrap_or_default();
                self.invalidate();
            }
            ControlId::ShowKeyBtn => {
                self.show_key = !self.show_key;
                let ch = if self.show_key { 0usize } else { '•' as usize };
                unsafe {
                    SendMessageW(
                        self.deepgram_edit,
                        EM_SETPASSWORDCHAR,
                        Some(WPARAM(ch)),
                        Some(LPARAM(0)),
                    );
                    let _ = InvalidateRect(Some(self.deepgram_edit), None, true);
                }
                self.invalidate();
            }
            ControlId::PaneADropdown
            | ControlId::PaneBDropdown
            | ControlId::FontFamilyDropdown
            | ControlId::DeviceDropdown
            | ControlId::SttProviderDropdown
            | ControlId::LocalModelDropdown
            | ControlId::TransProviderDropdown => {
                self.open_dropdown_menu(id, rect);
            }
            ControlId::CancelBtn => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            ControlId::SaveBtn => {
                self.save_and_close();
            }
            ControlId::DiarSlider | ControlId::FontSizeSlider | ControlId::OpacitySlider => {}
        }
    }

    fn save_and_close(&mut self) {
        self.draft.deepgram_api_key = get_edit_text(self.deepgram_edit);
        let raw_terms = get_edit_text(self.keyterms_edit);
        self.draft.keyterms = raw_terms
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();

        if let Err(err) = crate::hotkeys::parse_hotkey(&self.draft.toggle_hotkey) {
            let msg = to_wide(&err);
            let title = to_wide("Atajo inválido");
            unsafe {
                MessageBoxW(
                    Some(self.hwnd),
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OK | MB_ICONERROR,
                );
            }
            return;
        }

        let next = self.draft.clone().sanitized();
        let router = Arc::clone(&self.shared.router);
        let sink = self.shared.sink.clone();
        self.shared.rt.spawn(async move {
            let updated = router.update_settings(next).await;
            let _ = save_settings(&updated);
            sink.emit(AppEvent::SettingsUpdated(updated.clone()));
            if updated.stt_provider == SttProviderKind::Local
                || updated.stt_provider == SttProviderKind::Demo
                || !updated.deepgram_api_key.trim().is_empty()
            {
                let _ = router.start().await;
            }
        });

        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }

    fn render(&mut self) {
        if !self.ensure_d2d() {
            return;
        }

        let (w, h) = self.client_dip_size();
        let body_h = (h - FOOTER_H).max(60.0);
        let scale = window_dpi(self.hwnd) / 96.0;
        let pad = 20.0;
        let full_w = (w - pad * 2.0).max(260.0);
        let gap = 10.0;
        let half_w = (full_w - gap) * 0.5;
        let col2_x = pad + half_w + gap;

        let is_unified = self.draft.caption_mode == CaptionMode::Unified;
        let is_local = self.draft.stt_provider == SttProviderKind::Local;
        let is_deepgram = self.draft.stt_provider == SttProviderKind::Deepgram;

        let diar_status = get_diarizer_status();
        let loc_status = get_local_stt_status(&self.draft.local_model);
        let dict_status = self.shared.offline_dict.status();

        let mut hits: Vec<HitRegion> = Vec::new();
        let mut dg_edit_rect: Option<D2D_RECT_F> = None;
        let mut kt_edit_rect: Option<D2D_RECT_F> = None;

        let d = self.d2d.as_ref().unwrap();
        let hovered = self.hovered;

        unsafe {
            d.rt.BeginDraw();
            d.rt.Clear(Some(&color_f(BG_MAIN)));
            d.rt.PushAxisAlignedClip(
                &rect_f(0.0, 0.0, w, body_h),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let mut y = 16.0 - self.scroll_y;

        // ============================================================
        // 1. MODO DE SUBTÍTULOS
        // ============================================================
        d.draw_text(
            "MODO DE SUBTÍTULOS",
            11.0,
            true,
            rect_f(pad, y, pad + full_w, y + 16.0),
            TEXT_MUTED,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 22.0;

        let r_uni = rect_f(pad, y, pad + half_w, y + 34.0);
        let r_bi = rect_f(col2_x, y, col2_x + half_w, y + 34.0);
        draw_toggle_btn(
            d,
            r_uni,
            "Panel único · Hablantes (Auto ES/EN)",
            is_unified,
            hovered == Some(ControlId::ModeUnified),
        );
        draw_toggle_btn(
            d,
            r_bi,
            "2 Paneles separados (ES / EN)",
            !is_unified,
            hovered == Some(ControlId::ModeBilingual),
        );
        hits.push(HitRegion { id: ControlId::ModeUnified, rect: r_uni, in_footer: false });
        hits.push(HitRegion { id: ControlId::ModeBilingual, rect: r_bi, in_footer: false });
        y += 42.0;

        if is_unified {
            let card_h = if is_local { 138.0 } else { 52.0 };
            let card_r = rect_f(pad, y, pad + full_w, y + card_h);
            d.fill_round(card_r, 8.0, BG_CARD);
            d.stroke_round(card_r, 8.0, BORDER_SUBTLE, 1.0);

            d.draw_text(
                "Un solo panel que detecta inglés y español automáticamente y etiqueta cada voz como Hablante 1, Hablante 2, etc.",
                12.0,
                false,
                rect_f(pad + 12.0, y + 8.0, pad + full_w - 12.0, y + 44.0),
                TEXT_SECONDARY,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );

            if is_local {
                let sy = y + 48.0;
                let pct = (self.draft.diarization_threshold * 100.0).round() as i32;
                d.draw_text(
                    "Sensibilidad para distinguir voces (Local)",
                    12.0,
                    false,
                    rect_f(pad + 12.0, sy, pad + full_w - 60.0, sy + 18.0),
                    TEXT_SECONDARY,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
                d.draw_text(
                    &format!("{pct}%"),
                    12.0,
                    true,
                    rect_f(pad + full_w - 60.0, sy, pad + full_w - 12.0, sy + 18.0),
                    SKY_ACCENT,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                );
                let sl_r = rect_f(pad + 12.0, sy + 20.0, pad + full_w - 12.0, sy + 40.0);
                let norm = ((self.draft.diarization_threshold - 0.40) / 0.35).clamp(0.0, 1.0);
                draw_slider(d, sl_r, norm, hovered == Some(ControlId::DiarSlider));
                hits.push(HitRegion { id: ControlId::DiarSlider, rect: sl_r, in_footer: false });

                let status_r = rect_f(pad + 12.0, sy + 46.0, pad + full_w - 12.0, sy + 78.0);
                let msg = if diar_status.installed {
                    format!("✓ Detector de voces local listo ({})", diar_status.model_name)
                } else {
                    format!("⚠ Falta el modelo de voces: {}", diar_status.model_name)
                };
                draw_status_pill(d, status_r, &msg, diar_status.installed);
            }
            y += card_h + 16.0;
        } else {
            // Bilingual settings
            let swap_w = 38.0;
            let dd_w = (full_w - swap_w - gap * 2.0) * 0.5;
            d.draw_text(
                "Panel 1 (Izq / Arriba)",
                11.5,
                false,
                rect_f(pad, y, pad + dd_w, y + 16.0),
                TEXT_SECONDARY,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            d.draw_text(
                "Panel 2 (Der / Abajo)",
                11.5,
                false,
                rect_f(pad + dd_w + swap_w + gap * 2.0, y, pad + full_w, y + 16.0),
                TEXT_SECONDARY,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            y += 20.0;

            let r_pa = rect_f(pad, y, pad + dd_w, y + 34.0);
            let r_sw = rect_f(pad + dd_w + gap, y, pad + dd_w + gap + swap_w, y + 34.0);
            let r_pb = rect_f(pad + dd_w + swap_w + gap * 2.0, y, pad + full_w, y + 34.0);

            draw_dropdown(
                d,
                r_pa,
                get_language_meta(&self.draft.pane_a_lang).name,
                hovered == Some(ControlId::PaneADropdown),
            );
            draw_toggle_btn(d, r_sw, "⇄", false, hovered == Some(ControlId::SwapLangsBtn));
            draw_dropdown(
                d,
                r_pb,
                get_language_meta(&self.draft.pane_b_lang).name,
                hovered == Some(ControlId::PaneBDropdown),
            );
            hits.push(HitRegion { id: ControlId::PaneADropdown, rect: r_pa, in_footer: false });
            hits.push(HitRegion { id: ControlId::SwapLangsBtn, rect: r_sw, in_footer: false });
            hits.push(HitRegion { id: ControlId::PaneBDropdown, rect: r_pb, in_footer: false });
            y += 42.0;

            let r_lh = rect_f(pad, y, pad + half_w, y + 34.0);
            let r_lv = rect_f(col2_x, y, col2_x + half_w, y + 34.0);
            draw_toggle_btn(
                d,
                r_lh,
                "División Horizontal (lado a lado)",
                self.draft.layout == SplitLayout::Horizontal,
                hovered == Some(ControlId::LayoutHorizontal),
            );
            draw_toggle_btn(
                d,
                r_lv,
                "División Vertical (arriba / abajo)",
                self.draft.layout == SplitLayout::Vertical,
                hovered == Some(ControlId::LayoutVertical),
            );
            hits.push(HitRegion { id: ControlId::LayoutHorizontal, rect: r_lh, in_footer: false });
            hits.push(HitRegion { id: ControlId::LayoutVertical, rect: r_lv, in_footer: false });
            y += 44.0;

            // Global Hotkey Recorder
            d.draw_text(
                "ATAJO GLOBAL PARA ALTERNAR IDIOMA",
                11.0,
                true,
                rect_f(pad, y, pad + full_w, y + 16.0),
                TEXT_MUTED,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            y += 20.0;
            let r_hk = rect_f(pad, y, pad + full_w, y + 36.0);
            let hk_txt = if self.recording_hotkey {
                "Esperando combinación de teclas... (Esc para cancelar)".to_string()
            } else {
                format!("⌨  {}    —    Clic para cambiar", self.draft.toggle_hotkey)
            };
            draw_toggle_btn(
                d,
                r_hk,
                &hk_txt,
                self.recording_hotkey,
                hovered == Some(ControlId::HotkeyRecordBtn),
            );
            hits.push(HitRegion { id: ControlId::HotkeyRecordBtn, rect: r_hk, in_footer: false });
            y += 50.0;
        }

        // ============================================================
        // 2. TIPOGRAFÍA Y VENTANA
        // ============================================================
        d.draw_text(
            "TIPOGRAFÍA Y VENTANA",
            11.0,
            true,
            rect_f(pad, y, pad + full_w, y + 16.0),
            TEXT_MUTED,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 22.0;

        // Font size & Opacity sliders side-by-side
        d.draw_text(
            "Tamaño de fuente",
            12.0,
            false,
            rect_f(pad, y, pad + half_w - 86.0, y + 18.0),
            TEXT_SECONDARY,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        d.draw_text(
            &format!("{}px · {} líns", self.draft.font_size, self.max_lines.0),
            12.0,
            true,
            rect_f(pad + half_w - 90.0, y, pad + half_w, y + 18.0),
            SKY_ACCENT,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );

        let op_pct = (self.draft.opacity * 100.0).round() as i32;
        d.draw_text(
            "Opacidad del fondo",
            12.0,
            false,
            rect_f(col2_x, y, col2_x + half_w - 50.0, y + 18.0),
            TEXT_SECONDARY,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        d.draw_text(
            &format!("{op_pct}%"),
            12.0,
            true,
            rect_f(col2_x + half_w - 50.0, y, col2_x + half_w, y + 18.0),
            SKY_ACCENT,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 20.0;

        let r_fs = rect_f(pad, y, pad + half_w, y + 22.0);
        let r_op = rect_f(col2_x, y, col2_x + half_w, y + 22.0);
        draw_slider(
            d,
            r_fs,
            ((self.draft.font_size as f32 - 12.0) / 36.0).clamp(0.0, 1.0),
            hovered == Some(ControlId::FontSizeSlider),
        );
        draw_slider(
            d,
            r_op,
            ((self.draft.opacity - 0.55) / 0.45).clamp(0.0, 1.0),
            hovered == Some(ControlId::OpacitySlider),
        );
        hits.push(HitRegion { id: ControlId::FontSizeSlider, rect: r_fs, in_footer: false });
        hits.push(HitRegion { id: ControlId::OpacitySlider, rect: r_op, in_footer: false });
        y += 30.0;

        // Font family dropdown + Always on Top checkbox
        let r_ff = rect_f(pad, y, pad + half_w, y + 34.0);
        let font_lbl = FONT_OPTIONS
            .iter()
            .find(|(v, _)| *v == self.draft.font_family)
            .map(|(_, l)| *l)
            .unwrap_or(&self.draft.font_family);
        draw_dropdown(d, r_ff, font_lbl, hovered == Some(ControlId::FontFamilyDropdown));
        hits.push(HitRegion { id: ControlId::FontFamilyDropdown, rect: r_ff, in_footer: false });

        let r_aot = rect_f(col2_x, y, col2_x + half_w, y + 34.0);
        draw_checkbox(
            d,
            r_aot,
            "Siempre visible (Always on Top)",
            self.draft.always_on_top,
            hovered == Some(ControlId::AlwaysOnTopCheck),
        );
        hits.push(HitRegion { id: ControlId::AlwaysOnTopCheck, rect: r_aot, in_footer: false });
        y += 50.0;

        // ============================================================
        // 3. AUDIO Y MOTOR STT
        // ============================================================
        d.draw_text(
            "AUDIO Y MOTOR DE TRANSCRIPCIÓN (STT)",
            11.0,
            true,
            rect_f(pad, y, pad + full_w, y + 16.0),
            TEXT_MUTED,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 22.0;

        let r_asys = rect_f(pad, y, pad + half_w, y + 34.0);
        let r_amic = rect_f(col2_x, y, col2_x + half_w, y + 34.0);
        draw_toggle_btn(
            d,
            r_asys,
            "Audio del sistema (Loopback)",
            self.draft.audio_source == AudioSourceKind::System,
            hovered == Some(ControlId::AudioSystem),
        );
        draw_toggle_btn(
            d,
            r_amic,
            "Micrófono",
            self.draft.audio_source == AudioSourceKind::Microphone,
            hovered == Some(ControlId::AudioMic),
        );
        hits.push(HitRegion { id: ControlId::AudioSystem, rect: r_asys, in_footer: false });
        hits.push(HitRegion { id: ControlId::AudioMic, rect: r_amic, in_footer: false });
        y += 42.0;

        // Device dropdown + Refresh button
        let ref_w = 36.0;
        let r_dev = rect_f(pad, y, pad + full_w - ref_w - 8.0, y + 34.0);
        let r_ref = rect_f(pad + full_w - ref_w, y, pad + full_w, y + 34.0);
        let dev_lbl = match &self.draft.audio_device_id {
            None => "Dispositivo: Predeterminado de Windows".to_string(),
            Some(id) => self
                .filtered_devices()
                .iter()
                .find(|d| d.id == *id)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "Predeterminado de Windows".to_string()),
        };
        draw_dropdown(d, r_dev, &dev_lbl, hovered == Some(ControlId::DeviceDropdown));
        draw_toggle_btn(d, r_ref, "↻", false, hovered == Some(ControlId::RefreshDevicesBtn));
        hits.push(HitRegion { id: ControlId::DeviceDropdown, rect: r_dev, in_footer: false });
        hits.push(HitRegion { id: ControlId::RefreshDevicesBtn, rect: r_ref, in_footer: false });
        y += 42.0;

        // STT Provider dropdown
        let r_stt = rect_f(pad, y, pad + full_w, y + 34.0);
        let stt_lbl = match self.draft.stt_provider {
            SttProviderKind::Local => "Proveedor: Local Offline — Whisper GPU/CPU",
            SttProviderKind::Deepgram => "Proveedor: Deepgram Nova-3 (Streaming Cloud)",
            SttProviderKind::Demo => "Proveedor: Modo Demo / Simulación (Sin API key)",
        };
        draw_dropdown(d, r_stt, stt_lbl, hovered == Some(ControlId::SttProviderDropdown));
        hits.push(HitRegion { id: ControlId::SttProviderDropdown, rect: r_stt, in_footer: false });
        y += 42.0;

        if is_local {
            let r_mod = rect_f(pad, y, pad + full_w, y + 34.0);
            let mod_lbl = LOCAL_MODEL_OPTIONS
                .iter()
                .find(|(v, _)| *v == self.draft.local_model)
                .map(|(_, l)| *l)
                .unwrap_or(&self.draft.local_model);
            draw_dropdown(d, r_mod, mod_lbl, hovered == Some(ControlId::LocalModelDropdown));
            hits.push(HitRegion { id: ControlId::LocalModelDropdown, rect: r_mod, in_footer: false });
            y += 40.0;

            let loc_ok = loc_status.server_found
                && (loc_status.available_models.contains(&self.draft.local_model)
                    || loc_status.model_found);
            let loc_msg = if loc_ok {
                format!("✓ Motor local listo ({})", self.draft.local_model)
            } else {
                format!("⚠ Falta {} en {}", self.draft.local_model, loc_status.base_dir)
            };
            draw_status_pill(d, rect_f(pad, y, pad + full_w, y + 34.0), &loc_msg, loc_ok);
            y += 42.0;
        }

        if is_deepgram {
            d.draw_text(
                "Deepgram API Key",
                12.0,
                false,
                rect_f(pad, y, pad + full_w, y + 18.0),
                TEXT_SECONDARY,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            y += 20.0;
            let show_w = 64.0;
            let box_r = rect_f(pad, y, pad + full_w - show_w - 8.0, y + 34.0);
            let r_show = rect_f(pad + full_w - show_w, y, pad + full_w, y + 34.0);
            d.fill_round(box_r, 7.0, BG_INPUT);
            d.stroke_round(box_r, 7.0, BORDER_INPUT, 1.0);
            dg_edit_rect = Some(rect_f(box_r.left + 8.0, box_r.top + 6.0, box_r.right - 8.0, box_r.bottom - 6.0));
            draw_toggle_btn(
                d,
                r_show,
                if self.show_key { "Ocultar" } else { "Ver" },
                self.show_key,
                hovered == Some(ControlId::ShowKeyBtn),
            );
            hits.push(HitRegion { id: ControlId::ShowKeyBtn, rect: r_show, in_footer: false });
            y += 42.0;
        }

        if is_local || is_deepgram {
            d.draw_text(
                "Glosario / Términos clave (uno por línea)",
                12.0,
                false,
                rect_f(pad, y, pad + full_w, y + 18.0),
                TEXT_SECONDARY,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            y += 20.0;
            let box_r = rect_f(pad, y, pad + full_w, y + 66.0);
            d.fill_round(box_r, 7.0, BG_INPUT);
            d.stroke_round(box_r, 7.0, BORDER_INPUT, 1.0);
            kt_edit_rect = Some(rect_f(box_r.left + 8.0, box_r.top + 6.0, box_r.right - 8.0, box_r.bottom - 6.0));
            y += 76.0;
        }

        // ============================================================
        // 4. TRADUCCIÓN
        // ============================================================
        d.draw_text(
            "TRADUCCIÓN (CLIC DERECHO EN TEXTO)",
            11.0,
            true,
            rect_f(pad, y, pad + full_w, y + 16.0),
            TEXT_MUTED,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 22.0;

        let r_tr = rect_f(pad, y, pad + full_w, y + 34.0);
        let tr_lbl = match self.draft.translation_provider {
            TranslationProviderKind::Offline => {
                "Diccionario Offline EN↔ES (Instantáneo, sin internet)"
            }
            TranslationProviderKind::FreeApi => "API Gratuita online (MyMemory — Sin API key)",
        };
        draw_dropdown(d, r_tr, tr_lbl, hovered == Some(ControlId::TransProviderDropdown));
        hits.push(HitRegion { id: ControlId::TransProviderDropdown, rect: r_tr, in_footer: false });
        y += 40.0;

        if self.draft.translation_provider == TranslationProviderKind::Offline {
            let dict_msg = if dict_status.installed {
                format!(
                    "✓ Diccionario offline listo ({} EN→ES · {} ES→EN)",
                    dict_status.en_es_entries, dict_status.es_en_entries
                )
            } else {
                format!("⚠ No se encontró el diccionario en {}", dict_status.dict_dir)
            };
            draw_status_pill(d, rect_f(pad, y, pad + full_w, y + 34.0), &dict_msg, dict_status.installed);
            y += 42.0;
        }

        self.content_height = (y + self.scroll_y + 12.0).max(body_h);

        // Scrollbar indicator if content overflows
        if self.content_height > body_h {
            let max_scroll = (self.content_height - body_h).max(1.0);
            let bar_h = ((body_h / self.content_height) * body_h).clamp(28.0, body_h - 16.0);
            let bar_y = (self.scroll_y / max_scroll) * (body_h - bar_h - 8.0) + 4.0;
            d.fill_round(
                rect_f(w - 7.0, bar_y, w - 3.0, bar_y + bar_h),
                2.0,
                Rgba::from_rgb(255, 255, 255, 0.22),
            );
        }

        unsafe {
            d.rt.PopAxisAlignedClip();
        }

        // ============================================================
        // FIXED FOOTER BAR
        // ============================================================
        d.fill_rect(rect_f(0.0, body_h, w, h), Rgba::from_rgb(12, 15, 22, 1.0));
        d.draw_line(0.0, body_h, w, body_h, BORDER_SUBTLE, 1.0);

        let btn_y = body_h + 12.0;
        let r_save = rect_f(w - pad - 136.0, btn_y, w - pad, btn_y + 34.0);
        let r_cancel = rect_f(r_save.left - 10.0 - 96.0, btn_y, r_save.left - 10.0, btn_y + 34.0);

        draw_toggle_btn(d, r_cancel, "Cancelar", false, hovered == Some(ControlId::CancelBtn));
        draw_primary_btn(d, r_save, "Guardar cambios", hovered == Some(ControlId::SaveBtn));
        hits.push(HitRegion { id: ControlId::CancelBtn, rect: r_cancel, in_footer: true });
        hits.push(HitRegion { id: ControlId::SaveBtn, rect: r_save, in_footer: true });

        let end_res = unsafe { d.rt.EndDraw(None, None) };
        if end_res.is_err() {
            self.d2d = None;
        }

        // Position or hide the two native dark EDIT controls
        position_edit(self.deepgram_edit, dg_edit_rect, body_h, scale);
        position_edit(self.keyterms_edit, kt_edit_rect, body_h, scale);

        self.hits = hits;
    }
}

fn position_edit(hwnd: HWND, rect_opt: Option<D2D_RECT_F>, body_h: f32, scale: f32) {
    unsafe {
        if let Some(r) = rect_opt {
            if r.top >= 4.0 && r.bottom <= body_h - 4.0 {
                let x = (r.left * scale).round() as i32;
                let y = (r.top * scale).round() as i32;
                let w = ((r.right - r.left) * scale).round().max(10.0) as i32;
                let h = ((r.bottom - r.top) * scale).round().max(10.0) as i32;
                let _ = MoveWindow(hwnd, x, y, w, h, true);
                let _ = ShowWindow(hwnd, SW_SHOW);
                return;
            }
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

fn draw_toggle_btn(d: &SettingsD2d, r: D2D_RECT_F, label: &str, active: bool, hovered: bool) {
    let (bg, border, fg) = if active {
        (SKY_BG, SKY_BORDER, SKY_TEXT)
    } else if hovered {
        (BG_HOVER, BORDER_INPUT, TEXT_PRIMARY)
    } else {
        (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY)
    };
    d.fill_round(r, 7.0, bg);
    d.stroke_round(r, 7.0, border, 1.0);
    d.draw_text_medium(label, 12.0, r, fg, DWRITE_TEXT_ALIGNMENT_CENTER);
}

fn draw_primary_btn(d: &SettingsD2d, r: D2D_RECT_F, label: &str, hovered: bool) {
    let bg = if hovered {
        Rgba::from_rgb(125, 211, 252, 1.0)
    } else {
        Rgba::from_rgb(56, 189, 248, 1.0)
    };
    d.fill_round(r, 7.0, bg);
    d.draw_text(
        label,
        12.5,
        true,
        r,
        Rgba::from_rgb(10, 15, 25, 1.0),
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
}

fn draw_dropdown(d: &SettingsD2d, r: D2D_RECT_F, label: &str, hovered: bool) {
    let bg = if hovered { BG_HOVER } else { BG_INPUT };
    let border = if hovered { SKY_BORDER } else { BORDER_INPUT };
    d.fill_round(r, 7.0, bg);
    d.stroke_round(r, 7.0, border, 1.0);
    d.draw_text_medium(
        label,
        12.0,
        rect_f(r.left + 10.0, r.top, r.right - 26.0, r.bottom),
        TEXT_PRIMARY,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    d.draw_text(
        "▾",
        12.0,
        false,
        rect_f(r.right - 24.0, r.top, r.right - 6.0, r.bottom),
        TEXT_MUTED,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
}

fn draw_checkbox(d: &SettingsD2d, r: D2D_RECT_F, label: &str, checked: bool, hovered: bool) {
    let bg = if hovered { BG_HOVER } else { BG_CARD };
    d.fill_round(r, 7.0, bg);
    d.stroke_round(r, 7.0, if checked { SKY_BORDER } else { BORDER_SUBTLE }, 1.0);

    let box_sz = 16.0;
    let bx = r.left + 10.0;
    let by = (r.top + r.bottom - box_sz) * 0.5;
    let box_r = rect_f(bx, by, bx + box_sz, by + box_sz);
    if checked {
        d.fill_round(box_r, 4.0, SKY_ACCENT);
        d.draw_text(
            "✓",
            11.5,
            true,
            box_r,
            Rgba::from_rgb(10, 15, 25, 1.0),
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    } else {
        d.fill_round(box_r, 4.0, BG_INPUT);
        d.stroke_round(box_r, 4.0, BORDER_INPUT, 1.2);
    }
    d.draw_text_medium(
        label,
        12.0,
        rect_f(box_r.right + 8.0, r.top, r.right - 8.0, r.bottom),
        TEXT_PRIMARY,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
}

fn draw_slider(d: &SettingsD2d, r: D2D_RECT_F, norm: f32, hovered: bool) {
    let cy = (r.top + r.bottom) * 0.5;
    let track_h = 4.0;
    let track = rect_f(r.left, cy - track_h * 0.5, r.right, cy + track_h * 0.5);
    d.fill_round(track, 2.0, Rgba::from_rgb(255, 255, 255, 0.14));

    let thumb_x = r.left + norm.clamp(0.0, 1.0) * (r.right - r.left);
    let filled = rect_f(r.left, track.top, thumb_x.max(r.left + 2.0), track.bottom);
    d.fill_round(filled, 2.0, SKY_ACCENT);

    let thumb_r = if hovered { 7.5 } else { 6.5 };
    d.fill_circle(thumb_x, cy, thumb_r, Rgba::from_rgb(248, 250, 252, 1.0));
    d.fill_circle(thumb_x, cy, thumb_r - 2.0, SKY_ACCENT);
}

fn draw_status_pill(d: &SettingsD2d, r: D2D_RECT_F, text: &str, ok: bool) {
    let (bg, border, fg) = if ok {
        (EMERALD_BG, EMERALD_BORDER, EMERALD_TEXT)
    } else {
        (AMBER_BG, AMBER_BORDER, AMBER_TEXT)
    };
    d.fill_round(r, 7.0, bg);
    d.stroke_round(r, 7.0, border, 1.0);
    d.draw_text_medium(
        text,
        11.5,
        rect_f(r.left + 10.0, r.top, r.right - 10.0, r.bottom),
        fg,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
}

fn pt_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub fn close_settings_window() {
    let raw = SETTINGS_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(raw as *mut _));
        }
    }
}

pub fn open_or_focus_settings_window(
    parent: HWND,
    shared: Arc<AppShared>,
    max_lines: (u32, u32),
) {
    let existing = SETTINGS_HWND.load(Ordering::SeqCst);
    if existing != 0 {
        let hwnd = HWND(existing as *mut _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        return;
    }

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let class_name = to_wide("TerpCaptionsSettingsWindowD2D");

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(settings_wndproc),
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let dpi = window_dpi(parent);
    let scale = dpi / 96.0;
    let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VISIBLE;
    let ex_style = WS_EX_TOPMOST;

    let mut wr = RECT {
        left: 0,
        top: 0,
        right: (560.0 * scale).round() as i32,
        bottom: (640.0 * scale).round() as i32,
    };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut wr, style, false, ex_style, dpi as u32);
    }
    let win_w = wr.right - wr.left;
    let win_h = wr.bottom - wr.top;
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((screen_w - win_w) / 2).max(0);
    let y = ((screen_h - win_h) / 2).max(0);

    let title = to_wide("Configuración — terp-captions");
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            win_w,
            win_h,
            Some(parent),
            None,
            Some(hinstance.into()),
            None,
        )
    }) else {
        return;
    };

    enable_dark_titlebar(hwnd);
    SETTINGS_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

    let edit_brush = unsafe { CreateSolidBrush(COLORREF(0x00221712)) }; // RGB(18, 23, 34)
    let edit_font = create_ui_font((14.0 * scale).round() as i32);

    let draft = shared.router.get_settings();
    let deepgram_edit = create_child_edit(hwnd, ID_DEEPGRAM_EDIT, &draft.deepgram_api_key, edit_font, true, false);
    let keyterms_edit = create_child_edit(hwnd, ID_KEYTERMS_EDIT, &draft.keyterms.join("\r\n"), edit_font, false, true);

    let devices = list_audio_devices().unwrap_or_default();

    let state = Box::new(SettingsState {
        hwnd,
        shared,
        d2d: None,
        draft,
        devices,
        max_lines,
        recording_hotkey: false,
        show_key: false,
        scroll_y: 0.0,
        content_height: 600.0,
        hovered: None,
        dragging_slider: None,
        hits: Vec::new(),
        edit_brush,
        edit_font,
        deepgram_edit,
        keyterms_edit,
    });

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn settings_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(0x00F9F5F1));
            SetBkColor(hdc, COLORREF(0x00221712));
            LRESULT(state.edit_brush.0 as isize)
        }
        WM_SIZE => {
            let (_, h) = state.client_dip_size();
            let body_h = (h - FOOTER_H).max(60.0);
            let max_scroll = (state.content_height - body_h).max(0.0);
            state.scroll_y = state.scroll_y.clamp(0.0, max_scroll);
            state.invalidate();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            state.render();
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let (_, h) = state.client_dip_size();
            let body_h = (h - FOOTER_H).max(60.0);
            let max_scroll = (state.content_height - body_h).max(0.0);
            state.scroll_y = (state.scroll_y - delta * 0.35).clamp(0.0, max_scroll);
            state.invalidate();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = window_dpi(hwnd) / 96.0;
            let dx = x / scale;
            let dy = y / scale;

            if let Some((sid, track)) = state.dragging_slider {
                state.update_slider_from_x(sid, track, dx);
                return LRESULT(0);
            }

            let (_, h) = state.client_dip_size();
            let body_h = (h - FOOTER_H).max(60.0);
            let new_hov = state
                .hits
                .iter()
                .rev()
                .find(|hit| {
                    if !hit.in_footer && dy >= body_h {
                        return false;
                    }
                    pt_in_rect(dx, dy, hit.rect)
                })
                .map(|hit| hit.id);

            if new_hov != state.hovered {
                state.hovered = new_hov;
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = window_dpi(hwnd) / 96.0;
            let dx = x / scale;
            let dy = y / scale;
            let (_, h) = state.client_dip_size();
            let body_h = (h - FOOTER_H).max(60.0);

            if let Some(hit) = state.hits.iter().rev().find(|hit| {
                if !hit.in_footer && dy >= body_h {
                    return false;
                }
                pt_in_rect(dx, dy, hit.rect)
            }) {
                let id = hit.id;
                let rect = hit.rect;
                if matches!(
                    id,
                    ControlId::DiarSlider | ControlId::FontSizeSlider | ControlId::OpacitySlider
                ) {
                    state.dragging_slider = Some((id, rect));
                    SetCapture(hwnd);
                    state.update_slider_from_x(id, rect, dx);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.dragging_slider.is_some() {
                state.dragging_slider = None;
                let _ = ReleaseCapture();
                return LRESULT(0);
            }

            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = window_dpi(hwnd) / 96.0;
            let dx = x / scale;
            let dy = y / scale;
            let (_, h) = state.client_dip_size();
            let body_h = (h - FOOTER_H).max(60.0);

            if let Some(hit) = state
                .hits
                .iter()
                .rev()
                .find(|hit| {
                    if !hit.in_footer && dy >= body_h {
                        return false;
                    }
                    pt_in_rect(dx, dy, hit.rect)
                })
                .copied()
            {
                state.handle_click(hit.id, hit.rect);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if state.recording_hotkey {
                let vk = wparam.0 as u32;
                if vk == VK_ESCAPE.0 as u32 {
                    state.recording_hotkey = false;
                    state.invalidate();
                    return LRESULT(0);
                }
                let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let win = ((GetKeyState(VK_LWIN.0 as i32) | GetKeyState(VK_RWIN.0 as i32)) as u16
                    & 0x8000)
                    != 0;
                if let Some(formatted) = format_vk_hotkey(ctrl, alt, shift, win, vk) {
                    state.draft.toggle_hotkey = formatted;
                    state.recording_hotkey = false;
                    state.invalidate();
                }
                return LRESULT(0);
            }
            if wparam.0 as u32 == VK_ESCAPE.0 as u32 {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS_HWND.store(0, Ordering::SeqCst);
            let _ = DeleteObject(state.edit_brush.into());
            let _ = DeleteObject(state.edit_font.into());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_ui_font(height: i32) -> HFONT {
    let face = to_wide("Segoe UI");
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

fn create_child_edit(
    parent: HWND,
    id: usize,
    text: &str,
    font: HFONT,
    password: bool,
    multiline: bool,
) -> HWND {
    let cls = to_wide("EDIT");
    let txt = to_wide(text);
    let mut style = WS_CHILD | WS_TABSTOP;
    if multiline {
        style |= WS_VSCROLL
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            );
    } else {
        style |= windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    }
    if password {
        style |= windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_PASSWORD as u32);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
            PCWSTR(txt.as_ptr()),
            style,
            0,
            0,
            10,
            10,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap_or_default()
    };
    unsafe {
        SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    hwnd
}

fn get_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}
