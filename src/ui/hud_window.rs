use crate::config::{save_settings, AppSettings, CaptionMode, PaneId, SplitLayout, SttProviderKind};
use crate::events::{AppEvent, EventSink, WM_APP_EVENT};
use crate::hotkeys::{self, HOTKEY_TOGGLE_ID};
use crate::state::{
    compute_max_visible_lines, get_language_meta, get_speaker_style, short_lang_badge,
    BilingualTranscripts, Rgba, UnifiedTranscriptState,
};
use crate::stt::router::CaptionRouter;
use crate::stt::ConnectionState;
use crate::translate::offline::OfflineDictionary;
use crate::translate::TranslationQuery;
use crate::ui::clipboard::copy_text_to_clipboard;
use crate::ui::d2d::{hit_test_word_in_layout, layout_metrics, rect_f, D2dSurface};
use crate::ui::settings_window::{open_or_focus_settings_window, close_settings_window};
use crate::ui::translator_window::{
    close_translator_window, dispatch_translation_done, open_or_focus_translator_window,
};
use crate::ui::{enable_rounded_corners, to_wide, window_dpi};
use std::sync::{mpsc, Arc};
use tokio::runtime::Runtime;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows_numerics::Vector2;
use windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextLayout, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, EndPaint, InvalidateRect, ScreenToClient, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetClientRect, GetSystemMetrics, GetWindowLongPtrW, LoadCursorW, PostQuitMessage,
    RegisterClassExW, SetWindowLongPtrW, SetWindowPos, TrackPopupMenuEx, CS_DBLCLKS, GWLP_USERDATA,
    HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, MF_STRING, MINMAXINFO, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HOTKEY,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SIZE,
    WNDCLASSEXW, WS_CLIPCHILDREN, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOPMOST, WS_MINIMIZEBOX,
    WS_POPUP, WS_VISIBLE,
};

const TOOLBAR_HEIGHT: f32 = 32.0;
const RESIZE_BORDER_DIP: f32 = 6.0;
const CORNER_RESIZE_DIP: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarAction {
    TogglePlay,
    ToggleLayout,
    SwapLanguages,
    Clear,
    TogglePin,
    OpenSettings,
    Close,
}

#[derive(Clone, Copy)]
struct ToolbarButtonRect {
    action: ToolbarAction,
    rect: D2D_RECT_F,
}

struct RenderedTextHitBox {
    rect: D2D_RECT_F,
    layout: IDWriteTextLayout,
    text: String,
    language: String,
    pane: Option<PaneId>,
}

pub struct AppShared {
    pub rt: Arc<Runtime>,
    pub router: Arc<CaptionRouter>,
    pub offline_dict: Arc<OfflineDictionary>,
    pub sink: EventSink,
    pub main_hwnd: std::sync::atomic::AtomicIsize,
}

struct HudState {
    hwnd: HWND,
    shared: Arc<AppShared>,
    rx: mpsc::Receiver<AppEvent>,
    surface: Option<D2dSurface>,
    settings: AppSettings,
    transcripts: BilingualTranscripts,
    unified: UnifiedTranscriptState,
    connection_state: ConnectionState,
    status_message: String,
    audio_level: f32,
    is_hovered: bool,
    tracking_leave: bool,
    hovered_button: Option<ToolbarAction>,
    toolbar_buttons: Vec<ToolbarButtonRect>,
    pane_a_rect: D2D_RECT_F,
    pane_b_rect: D2D_RECT_F,
    max_lines: (u32, u32),
    text_hit_boxes: Vec<RenderedTextHitBox>,
}

impl HudState {
    fn is_listening(&self) -> bool {
        matches!(
            self.connection_state,
            ConnectionState::Listening | ConnectionState::Connecting
        )
    }

    fn toolbar_visible(&self) -> bool {
        self.is_hovered || !self.is_listening() || self.connection_state == ConnectionState::Error
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn apply_always_on_top(&self, on_top: bool) {
        unsafe {
            let insert_after = if on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(
                self.hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    fn process_events(&mut self) {
        let mut dirty = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::Transcript(payload) => {
                    self.transcripts.apply(&payload);
                    self.unified.apply(&payload);
                    dirty = true;
                }
                AppEvent::Status(status) => {
                    self.connection_state = status.state;
                    self.status_message = status.message;
                    dirty = true;
                }
                AppEvent::ActivePaneChanged { active_pane, .. } => {
                    self.settings.active_pane = active_pane;
                    dirty = true;
                }
                AppEvent::AudioLevel(level) => {
                    if (self.audio_level - level).abs() > 0.015 || (level == 0.0 && self.audio_level != 0.0) {
                        self.audio_level = level;
                        dirty = true;
                    }
                }
                AppEvent::SettingsUpdated(next) => {
                    let prev_top = self.settings.always_on_top;
                    let prev_hk = self.settings.toggle_hotkey.clone();
                    self.settings = next;
                    if prev_top != self.settings.always_on_top {
                        self.apply_always_on_top(self.settings.always_on_top);
                    }
                    if prev_hk != self.settings.toggle_hotkey {
                        let _ = hotkeys::register_toggle_shortcut(self.hwnd, &self.settings.toggle_hotkey);
                    }
                    dirty = true;
                }
                AppEvent::TranslationDone { request_id, result } => {
                    dispatch_translation_done(request_id, result);
                }
            }
        }
        if dirty {
            self.invalidate();
        }
    }

    fn handle_toolbar_action(&mut self, action: ToolbarAction) {
        match action {
            ToolbarAction::TogglePlay => {
                if self.is_listening() {
                    let router = Arc::clone(&self.shared.router);
                    self.shared.rt.spawn(async move {
                        let _ = router.stop().await;
                    });
                } else {
                    if self.settings.stt_provider == SttProviderKind::Deepgram
                        && self.settings.deepgram_api_key.trim().is_empty()
                    {
                        open_or_focus_settings_window(
                            self.hwnd,
                            Arc::clone(&self.shared),
                            self.max_lines,
                        );
                        return;
                    }
                    self.connection_state = ConnectionState::Connecting;
                    self.status_message = "Conectando...".into();
                    self.invalidate();
                    let router = Arc::clone(&self.shared.router);
                    self.shared.rt.spawn(async move {
                        let _ = router.start().await;
                    });
                }
            }
            ToolbarAction::ToggleLayout => {
                let mut next = self.settings.clone();
                next.layout = match next.layout {
                    SplitLayout::Horizontal => SplitLayout::Vertical,
                    SplitLayout::Vertical => SplitLayout::Horizontal,
                };
                self.persist_and_apply_settings(next);
            }
            ToolbarAction::SwapLanguages => {
                let mut next = self.settings.clone();
                std::mem::swap(&mut next.pane_a_lang, &mut next.pane_b_lang);
                self.transcripts.swap();
                self.persist_and_apply_settings(next);
            }
            ToolbarAction::Clear => {
                self.transcripts.clear();
                self.unified.clear();
                if self.settings.caption_mode == CaptionMode::Unified {
                    let router = Arc::clone(&self.shared.router);
                    self.shared.rt.spawn(async move {
                        router.reset_speakers().await;
                    });
                }
                self.invalidate();
            }
            ToolbarAction::TogglePin => {
                let mut next = self.settings.clone();
                next.always_on_top = !next.always_on_top;
                self.persist_and_apply_settings(next);
            }
            ToolbarAction::OpenSettings => {
                open_or_focus_settings_window(self.hwnd, Arc::clone(&self.shared), self.max_lines);
            }
            ToolbarAction::Close => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
        }
    }

    fn persist_and_apply_settings(&mut self, next: AppSettings) {
        let prev_top = self.settings.always_on_top;
        self.settings = next.clone();
        if prev_top != self.settings.always_on_top {
            self.apply_always_on_top(self.settings.always_on_top);
        }
        self.invalidate();

        let router = Arc::clone(&self.shared.router);
        let sink = self.shared.sink.clone();
        self.shared.rt.spawn(async move {
            let updated = router.update_settings(next).await;
            let _ = save_settings(&updated);
            sink.emit(AppEvent::SettingsUpdated(updated));
        });
    }

    fn handle_left_click(&mut self, dip_x: f32, dip_y: f32) {
        if self.toolbar_visible() {
            for btn in &self.toolbar_buttons {
                if pt_in_rect(dip_x, dip_y, btn.rect) {
                    let action = btn.action;
                    self.handle_toolbar_action(action);
                    return;
                }
            }
        }

        if self.settings.caption_mode == CaptionMode::Bilingual && dip_y >= TOOLBAR_HEIGHT {
            let target = if pt_in_rect(dip_x, dip_y, self.pane_a_rect) {
                Some(PaneId::A)
            } else if pt_in_rect(dip_x, dip_y, self.pane_b_rect) {
                Some(PaneId::B)
            } else {
                None
            };
            if let Some(pane) = target {
                self.settings.active_pane = pane;
                self.invalidate();
                let router = Arc::clone(&self.shared.router);
                self.shared.rt.spawn(async move {
                    if router.set_active_pane(pane).await.is_ok() {
                        let cur = router.get_settings();
                        let _ = save_settings(&cur);
                    }
                });
            }
        }
    }

    fn handle_right_click(&mut self, client_x: i32, client_y: i32) {
        let scale = window_dpi(self.hwnd) / 96.0;
        let dip_x = client_x as f32 / scale;
        let dip_y = client_y as f32 / scale;

        let mut hit: Option<(String, String, String, Option<PaneId>)> = None;
        for hb in self.text_hit_boxes.iter().rev() {
            if pt_in_rect(dip_x, dip_y, hb.rect) {
                let word = hit_test_word_in_layout(
                    &hb.layout,
                    &hb.text,
                    dip_x - hb.rect.left,
                    dip_y - hb.rect.top,
                )
                .unwrap_or_else(|| hb.text.clone());
                hit = Some((word, hb.text.clone(), hb.language.clone(), hb.pane));
                break;
            }
        }

        let Some((word, full_text, source_lang, pane_opt)) = hit else {
            return;
        };

        let (resolved_src, resolved_dst) = match pane_opt {
            Some(PaneId::A) => (self.settings.pane_a_lang.clone(), self.settings.pane_b_lang.clone()),
            Some(PaneId::B) => (self.settings.pane_b_lang.clone(), self.settings.pane_a_lang.clone()),
            None => {
                if source_lang.to_ascii_lowercase().starts_with("es") {
                    ("es-419".to_string(), "en-US".to_string())
                } else {
                    ("en-US".to_string(), "es-419".to_string())
                }
            }
        };

        let src_meta = get_language_meta(&resolved_src);
        let dst_meta = get_language_meta(&resolved_dst);
        let preview = truncate_preview(&word, 24);

        let mut screen_pt = POINT {
            x: client_x,
            y: client_y,
        };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut screen_pt);
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };
            let lbl_translate = to_wide(&format!(
                "Traducir \"{preview}\" ({} → {})",
                src_meta.short_label, dst_meta.short_label
            ));
            let lbl_copy_word = to_wide(&format!("Copiar \"{preview}\""));
            let lbl_copy_line = to_wide("Copiar frase completa");

            let _ = AppendMenuW(hmenu, MF_STRING, 101, PCWSTR(lbl_translate.as_ptr()));
            let _ = AppendMenuW(hmenu, MF_STRING, 102, PCWSTR(lbl_copy_word.as_ptr()));
            if full_text != word {
                let _ = AppendMenuW(hmenu, MF_STRING, 103, PCWSTR(lbl_copy_line.as_ptr()));
            }

            let cmd = TrackPopupMenuEx(
                hmenu,
                (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD).0,
                screen_pt.x,
                screen_pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(hmenu);

            match cmd.0 {
                101 => {
                    open_or_focus_translator_window(
                        self.hwnd,
                        Arc::clone(&self.shared),
                        TranslationQuery {
                            text: word,
                            source_lang: resolved_src,
                            target_lang: resolved_dst,
                        },
                    );
                }
                102 => {
                    let _ = copy_text_to_clipboard(self.hwnd, &word);
                }
                103 => {
                    let _ = copy_text_to_clipboard(self.hwnd, &full_text);
                }
                _ => {}
            }
        }
    }

    fn ensure_surface(&mut self) -> Option<&mut D2dSurface> {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let w = (rc.right - rc.left).max(1) as u32;
        let h = (rc.bottom - rc.top).max(1) as u32;
        let dpi = window_dpi(self.hwnd);

        if self.surface.is_none() {
            if let Ok(s) = D2dSurface::new(self.hwnd, w, h, dpi) {
                self.surface = Some(s);
            }
        } else if let Some(s) = self.surface.as_mut() {
            if s.resize(w, h, dpi).is_err() {
                self.surface = D2dSurface::new(self.hwnd, w, h, dpi).ok();
            }
        }
        self.surface.as_mut()
    }

    fn render(&mut self) {
        self.text_hit_boxes.clear();
        self.toolbar_buttons.clear();

        if self.ensure_surface().is_none() {
            return;
        }

        // Snapshot data needed during draw so we don't fight the borrow checker on `self.surface`.
        let surface = self.surface.as_ref().unwrap();
        let size = surface.dip_size();
        let w = size.width;
        let h = size.height;
        let opacity = self.settings.opacity.clamp(0.55, 1.0);
        let is_listening = self.is_listening();
        let toolbar_vis = self.toolbar_visible();
        let is_error = self.connection_state == ConnectionState::Error;

        surface.begin_draw();

        // Outer translucent rounded HUD shell
        let shell_rect = rect_f(0.5, 0.5, (w - 0.5).max(1.0), (h - 0.5).max(1.0));
        surface.fill_rounded_rect(shell_rect, 12.0, Rgba::from_rgb(12, 15, 22, opacity));
        surface.stroke_rounded_rect(shell_rect, 12.0, Rgba::from_rgb(255, 255, 255, 0.16), 1.0);

        // Clip interior to HUD bounds
        unsafe {
            surface
                .dc
                .PushAxisAlignedClip(&rect_f(1.0, 1.0, (w - 1.0).max(2.0), (h - 1.0).max(2.0)), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        // 1. Hover Toolbar
        let mut buttons_out = Vec::new();
        if toolbar_vis {
            surface.fill_rect(
                rect_f(1.0, 1.0, w - 1.0, TOOLBAR_HEIGHT),
                Rgba::from_rgb(10, 13, 20, 0.62),
            );
            surface.draw_line(
                1.0,
                TOOLBAR_HEIGHT,
                w - 1.0,
                TOOLBAR_HEIGHT,
                Rgba::from_rgb(255, 255, 255, 0.10),
                1.0,
            );

            // Drag grip (6 tiny dots)
            let grip_color = Rgba::from_rgb(148, 163, 184, 0.85);
            for gx in 0..3 {
                for gy in 0..2 {
                    surface.fill_circle(
                        14.0 + gx as f32 * 4.0,
                        13.5 + gy as f32 * 4.5,
                        1.1,
                        grip_color,
                    );
                }
            }

            // Right-side icon buttons (laid out right-to-left)
            let mut actions = vec![
                ToolbarAction::Close,
                ToolbarAction::OpenSettings,
                ToolbarAction::TogglePin,
                ToolbarAction::Clear,
            ];
            if self.settings.caption_mode == CaptionMode::Bilingual {
                actions.push(ToolbarAction::SwapLanguages);
                actions.push(ToolbarAction::ToggleLayout);
            }
            actions.push(ToolbarAction::TogglePlay);

            let btn_size = 24.0;
            let btn_gap = 2.0;
            let mut cursor_x = w - 8.0;
            for action in actions {
                let left = cursor_x - btn_size;
                let r = rect_f(left, 4.0, cursor_x, 4.0 + btn_size);
                let is_hov = self.hovered_button == Some(action);
                let is_active = match action {
                    ToolbarAction::TogglePlay => is_listening,
                    ToolbarAction::TogglePin => self.settings.always_on_top,
                    _ => false,
                };
                let is_danger = action == ToolbarAction::Close;

                if is_hov {
                    let bg = if is_danger {
                        Rgba::from_rgb(244, 63, 94, 0.28)
                    } else if is_active {
                        Rgba::from_rgb(56, 189, 248, 0.30)
                    } else {
                        Rgba::from_rgb(255, 255, 255, 0.12)
                    };
                    surface.fill_rounded_rect(r, 6.0, bg);
                } else if is_active {
                    surface.fill_rounded_rect(r, 6.0, Rgba::from_rgb(56, 189, 248, 0.18));
                }

                let icon_color = if is_danger && is_hov {
                    Rgba::from_rgb(254, 205, 211, 1.0)
                } else if is_active {
                    Rgba::from_rgb(125, 211, 252, 1.0)
                } else if is_hov {
                    Rgba::from_rgb(248, 250, 252, 1.0)
                } else {
                    Rgba::from_rgb(203, 213, 225, 0.92)
                };

                draw_toolbar_icon(
                    surface,
                    action,
                    r,
                    icon_color,
                    is_listening,
                    self.settings.layout,
                    self.settings.always_on_top,
                );
                buttons_out.push(ToolbarButtonRect { action, rect: r });
                cursor_x = left - btn_gap;
            }

            // Status message + optional hotkey pill
            let status_right = (cursor_x - 8.0).max(40.0);
            let status_text = if self.status_message.is_empty() {
                if is_listening {
                    "Escuchando"
                } else {
                    "En pausa"
                }
            } else {
                &self.status_message
            };
            let status_color = if is_error {
                Rgba::from_rgb(253, 164, 175, 1.0)
            } else {
                Rgba::from_rgb(203, 213, 225, 0.92)
            };

            let mut text_end_x = status_right;
            if self.settings.caption_mode == CaptionMode::Bilingual && w > 440.0 {
                let hk = &self.settings.toggle_hotkey;
                let hk_w = surface.measure_text_width(hk, "Segoe UI", 10.0, false) + 12.0;
                if status_right - hk_w > 110.0 {
                    let hk_rect = rect_f(status_right - hk_w, 7.0, status_right, 25.0);
                    surface.fill_rounded_rect(hk_rect, 4.0, Rgba::from_rgb(255, 255, 255, 0.06));
                    surface.stroke_rounded_rect(hk_rect, 4.0, Rgba::from_rgb(255, 255, 255, 0.16), 1.0);
                    surface.draw_text_simple(
                        hk,
                        "Segoe UI",
                        10.0,
                        false,
                        hk_rect,
                        Rgba::from_rgb(203, 213, 225, 0.95),
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    );
                    text_end_x = hk_rect.left - 8.0;
                }
            }

            surface.draw_text_simple(
                status_text,
                "Segoe UI",
                11.0,
                false,
                rect_f(32.0, 2.0, text_end_x, TOOLBAR_HEIGHT - 2.0),
                status_color,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }

        // 2. Main Caption Content Area
        let content_top = if toolbar_vis { TOOLBAR_HEIGHT } else { 4.0 };
        let content_rect = rect_f(1.0, content_top, w - 1.0, (h - 2.0).max(content_top + 10.0));

        let mut hit_boxes_out = Vec::new();
        let mut new_pane_a = D2D_RECT_F::default();
        let mut new_pane_b = D2D_RECT_F::default();
        let new_max_lines;

        match self.settings.caption_mode {
            CaptionMode::Unified => {
                let max_l = draw_unified_pane(
                    surface,
                    content_rect,
                    &self.settings,
                    &self.unified,
                    is_listening,
                    self.audio_level,
                    self.is_hovered,
                    &mut hit_boxes_out,
                );
                new_max_lines = (max_l, max_l);
            }
            CaptionMode::Bilingual => {
                let (ra, rb) = match self.settings.layout {
                    SplitLayout::Horizontal => {
                        let mid = (content_rect.left + content_rect.right) * 0.5;
                        surface.draw_line(
                            mid,
                            content_rect.top,
                            mid,
                            content_rect.bottom,
                            Rgba::from_rgb(255, 255, 255, 0.12),
                            1.0,
                        );
                        (
                            rect_f(content_rect.left, content_rect.top, mid, content_rect.bottom),
                            rect_f(mid, content_rect.top, content_rect.right, content_rect.bottom),
                        )
                    }
                    SplitLayout::Vertical => {
                        let mid = (content_rect.top + content_rect.bottom) * 0.5;
                        surface.draw_line(
                            content_rect.left,
                            mid,
                            content_rect.right,
                            mid,
                            Rgba::from_rgb(255, 255, 255, 0.12),
                            1.0,
                        );
                        (
                            rect_f(content_rect.left, content_rect.top, content_rect.right, mid),
                            rect_f(content_rect.left, mid, content_rect.right, content_rect.bottom),
                        )
                    }
                };
                new_pane_a = ra;
                new_pane_b = rb;

                let la = draw_bilingual_pane(
                    surface,
                    ra,
                    PaneId::A,
                    &self.settings.pane_a_lang,
                    self.settings.active_pane == PaneId::A,
                    is_listening,
                    self.audio_level,
                    self.is_hovered,
                    &self.settings,
                    &self.transcripts.a,
                    &mut hit_boxes_out,
                );
                let lb = draw_bilingual_pane(
                    surface,
                    rb,
                    PaneId::B,
                    &self.settings.pane_b_lang,
                    self.settings.active_pane == PaneId::B,
                    is_listening,
                    self.audio_level,
                    self.is_hovered,
                    &self.settings,
                    &self.transcripts.b,
                    &mut hit_boxes_out,
                );
                new_max_lines = (la, lb);
            }
        }

        unsafe {
            surface.dc.PopAxisAlignedClip();
        }

        if surface.end_draw().is_err() {
            self.surface = None;
        }

        self.toolbar_buttons = buttons_out;
        self.text_hit_boxes = hit_boxes_out;
        self.pane_a_rect = new_pane_a;
        self.pane_b_rect = new_pane_b;
        self.max_lines = new_max_lines;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_unified_pane(
    surface: &D2dSurface,
    rect: D2D_RECT_F,
    settings: &AppSettings,
    transcript: &UnifiedTranscriptState,
    is_listening: bool,
    audio_level: f32,
    is_hovered: bool,
    hit_boxes: &mut Vec<RenderedTextHitBox>,
) -> u32 {
    surface.fill_rect(rect, Rgba::from_rgb(255, 255, 255, 0.02));

    let pad_x = 16.0;
    let pad_y = 8.0;
    let header_h = 22.0;

    // Header pill: AUTO · ES/EN
    let pill_w = 104.0;
    let pill_rect = rect_f(
        rect.left + pad_x,
        rect.top + pad_y,
        rect.left + pad_x + pill_w,
        rect.top + pad_y + 20.0,
    );
    surface.fill_rounded_rect(pill_rect, 5.0, Rgba::from_rgb(56, 189, 248, 0.14));
    surface.stroke_rounded_rect(pill_rect, 5.0, Rgba::from_rgb(56, 189, 248, 0.35), 1.0);

    let dot_r = if is_listening {
        3.0 * (1.0 + (audio_level * 2.2).min(0.6))
    } else {
        3.0
    };
    let dot_color = if is_listening {
        Rgba::from_rgb(56, 189, 248, 1.0)
    } else {
        Rgba::from_rgb(100, 116, 139, 1.0)
    };
    surface.fill_circle(pill_rect.left + 10.0, (pill_rect.top + pill_rect.bottom) * 0.5, dot_r, dot_color);
    surface.draw_text_simple(
        "AUTO · ES/EN",
        "Segoe UI",
        10.5,
        true,
        rect_f(pill_rect.left + 17.0, pill_rect.top, pill_rect.right - 4.0, pill_rect.bottom),
        Rgba::from_rgb(56, 189, 248, 1.0),
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );

    // Speaker count label
    let sp_count = transcript.speaker_count();
    let count_text = if sp_count > 0 {
        format!(
            "{sp_count} {}",
            if sp_count == 1 {
                "hablante detectado"
            } else {
                "hablantes detectados"
            }
        )
    } else if is_listening {
        "Escuchando voces...".to_string()
    } else {
        "En pausa".to_string()
    };
    surface.draw_text_simple(
        &count_text,
        "Segoe UI",
        11.0,
        false,
        rect_f(pill_rect.right + 8.0, pill_rect.top, rect.right - 80.0, pill_rect.bottom),
        Rgba::from_rgb(203, 213, 225, 0.85),
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );

    // Exact line capacity viewport
    let text_area_top = rect.top + pad_y + header_h + 4.0;
    let text_area_bottom = (rect.bottom - pad_y).max(text_area_top + 12.0);
    let avail_h = (text_area_bottom - text_area_top).max(0.0);
    let metrics = compute_max_visible_lines(avail_h, settings.font_size);

    if is_hovered {
        let lines_lbl = format!(
            "{} {}",
            metrics.max_lines,
            if metrics.max_lines == 1 { "línea" } else { "líneas" }
        );
        surface.draw_text_simple(
            &lines_lbl,
            "Segoe UI",
            10.0,
            false,
            rect_f(rect.right - 76.0, pill_rect.top, rect.right - pad_x, pill_rect.bottom),
            Rgba::from_rgb(148, 163, 184, 0.85),
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    let viewport = rect_f(
        rect.left + pad_x,
        (text_area_bottom - metrics.viewport_height_px).max(text_area_top),
        (rect.right - pad_x).max(rect.left + pad_x + 40.0),
        text_area_bottom,
    );

    let has_text = !transcript.segments.is_empty()
        || transcript
            .interim
            .as_ref()
            .is_some_and(|i| !i.text.is_empty());

    if !has_text {
        let ph_size = ((settings.font_size as f32) * 0.78).round().max(13.0);
        surface.draw_text_simple(
            "Listo para subtítulos unificados con detección de hablantes...",
            &settings.font_family,
            ph_size,
            false,
            rect_f(viewport.left, viewport.bottom - metrics.line_height_px, viewport.right, viewport.bottom),
            Rgba::from_rgb(148, 163, 184, 0.75),
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        return metrics.max_lines;
    }

    let Some(fmt) = surface.create_text_format(
        &settings.font_family,
        settings.font_size as f32,
        DWRITE_FONT_WEIGHT_NORMAL,
        Some(metrics.line_height_px),
    ) else {
        return metrics.max_lines;
    };

    // Build visible items from bottom to top until viewport is filled
    let badge_col_w = if viewport.right - viewport.left > 480.0 {
        104.0
    } else {
        64.0
    };
    let text_x = viewport.left + badge_col_w + 8.0;
    let text_w = (viewport.right - text_x).max(60.0);

    struct DrawRow {
        badge_text: String,
        badge_accent: Rgba,
        badge_bg: Rgba,
        layout: IDWriteTextLayout,
        text: String,
        language: String,
        height: f32,
        is_interim: bool,
    }

    let mut rows: Vec<DrawRow> = Vec::new();
    let mut used_h = 0.0f32;
    let limit_h = metrics.viewport_height_px + metrics.line_height_px;

    if let Some(interim) = &transcript.interim {
        if !interim.text.is_empty() {
            if let Some(layout) = surface.create_text_layout(&interim.text, &fmt, text_w, 2000.0) {
                let h = layout_metrics(&layout)
                    .map(|m| m.height)
                    .unwrap_or(metrics.line_height_px)
                    .max(metrics.line_height_px);
                let (badge_text, badge_accent, badge_bg) = if let Some(sp) = interim.speaker {
                    let st = get_speaker_style(sp);
                    let lbl = if badge_col_w > 80.0 {
                        st.label
                    } else {
                        format!("H{sp}")
                    };
                    (lbl, st.accent.with_alpha(0.85), st.tint_bg)
                } else {
                    (
                        "...".to_string(),
                        Rgba::from_rgb(148, 163, 184, 0.9),
                        Rgba::from_rgb(255, 255, 255, 0.06),
                    )
                };
                used_h += h;
                rows.push(DrawRow {
                    badge_text,
                    badge_accent,
                    badge_bg,
                    layout,
                    text: interim.text.clone(),
                    language: interim.language.clone(),
                    height: h,
                    is_interim: true,
                });
            }
        }
    }

    for seg in transcript.segments.iter().rev() {
        if used_h >= limit_h {
            break;
        }
        let Some(layout) = surface.create_text_layout(&seg.text, &fmt, text_w, 2000.0) else {
            continue;
        };
        let h = layout_metrics(&layout)
            .map(|m| m.height)
            .unwrap_or(metrics.line_height_px)
            .max(metrics.line_height_px);
        let st = get_speaker_style(seg.speaker);
        let lang_tag = short_lang_badge(&seg.language);
        let badge_text = if badge_col_w > 80.0 {
            match lang_tag {
                Some(l) => format!("{} · {l}", st.label),
                None => st.label,
            }
        } else {
            match lang_tag {
                Some(l) => format!("H{} · {l}", seg.speaker),
                None => format!("H{}", seg.speaker),
            }
        };
        used_h += h;
        rows.push(DrawRow {
            badge_text,
            badge_accent: st.accent,
            badge_bg: st.tint_bg,
            layout,
            text: seg.text.clone(),
            language: seg.language.clone(),
            height: h,
            is_interim: false,
        });
    }

    unsafe {
        surface
            .dc
            .PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    let final_brush = surface.brush(Rgba::from_rgb(248, 250, 252, 1.0));
    let interim_brush = surface.brush(Rgba::from_rgb(203, 213, 225, 0.80));
    let badge_font_sz = ((settings.font_size as f32) * 0.56).round().clamp(10.5, 13.0);

    let mut cur_bottom = viewport.bottom;
    for row in rows {
        let row_top = cur_bottom - row.height;
        // Draw speaker badge aligned to the first line of this paragraph
        let badge_h = (metrics.line_height_px * 0.72).clamp(18.0, 24.0);
        let badge_top = row_top + (metrics.line_height_px - badge_h) * 0.5;
        let badge_rect = rect_f(viewport.left, badge_top, viewport.left + badge_col_w, badge_top + badge_h);
        if badge_rect.bottom > viewport.top {
            surface.fill_rounded_rect(badge_rect, 4.0, row.badge_bg);
            surface.stroke_rounded_rect(badge_rect, 4.0, row.badge_accent.with_alpha(0.35), 1.0);
            surface.draw_text_simple(
                &row.badge_text,
                "Segoe UI",
                badge_font_sz,
                true,
                badge_rect,
                row.badge_accent,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }

        if let Some(brush) = if row.is_interim {
            interim_brush.as_ref()
        } else {
            final_brush.as_ref()
        } {
            unsafe {
                surface.dc.DrawTextLayout(
                    Vector2 { X: text_x, Y: row_top },
                    &row.layout,
                    brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }

        hit_boxes.push(RenderedTextHitBox {
            rect: rect_f(text_x, row_top, viewport.right, cur_bottom),
            layout: row.layout,
            text: row.text,
            language: row.language,
            pane: None,
        });

        cur_bottom = row_top;
        if cur_bottom <= viewport.top {
            break;
        }
    }

    unsafe {
        surface.dc.PopAxisAlignedClip();
    }

    metrics.max_lines
}

#[allow(clippy::too_many_arguments)]
fn draw_bilingual_pane(
    surface: &D2dSurface,
    rect: D2D_RECT_F,
    pane_id: PaneId,
    lang_code: &str,
    is_active: bool,
    is_listening: bool,
    audio_level: f32,
    is_hovered: bool,
    settings: &AppSettings,
    transcript: &crate::state::PaneTranscriptState,
    hit_boxes: &mut Vec<RenderedTextHitBox>,
) -> u32 {
    let lang = get_language_meta(lang_code);
    let alpha_mul = if is_active { 1.0 } else { 0.62 };

    if is_active {
        surface.fill_rect(rect, Rgba::from_rgb(255, 255, 255, 0.035));
        // Left 3px active accent bar
        surface.fill_rounded_rect(
            rect_f(rect.left, rect.top + 8.0, rect.left + 3.0, (rect.bottom - 8.0).max(rect.top + 12.0)),
            1.5,
            lang.accent,
        );
    }

    let pad_x = 14.0;
    let pad_y = 8.0;
    let header_h = 22.0;

    // Language pill
    let pill_w = 42.0;
    let pill_rect = rect_f(
        rect.left + pad_x,
        rect.top + pad_y,
        rect.left + pad_x + pill_w,
        rect.top + pad_y + 20.0,
    );
    let pill_bg = if is_active {
        lang.tint_bg
    } else {
        Rgba::from_rgb(255, 255, 255, 0.06)
    };
    let pill_border = if is_active {
        lang.accent.with_alpha(0.38)
    } else {
        Rgba::from_rgb(255, 255, 255, 0.12)
    };
    let pill_fg = if is_active {
        lang.accent
    } else {
        Rgba::from_rgb(203, 213, 225, 0.85)
    };
    surface.fill_rounded_rect(pill_rect, 5.0, pill_bg);
    surface.stroke_rounded_rect(pill_rect, 5.0, pill_border, 1.0);

    let dot_r = if is_active && is_listening {
        3.0 * (1.0 + (audio_level * 2.2).min(0.6))
    } else {
        3.0
    };
    let dot_color = if is_active {
        lang.accent
    } else {
        Rgba::from_rgb(100, 116, 139, 1.0)
    };
    surface.fill_circle(pill_rect.left + 9.0, (pill_rect.top + pill_rect.bottom) * 0.5, dot_r, dot_color);
    surface.draw_text_simple(
        lang.short_label,
        "Segoe UI",
        10.5,
        true,
        rect_f(pill_rect.left + 15.0, pill_rect.top, pill_rect.right - 3.0, pill_rect.bottom),
        pill_fg,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );

    let state_lbl = if is_active {
        if is_listening {
            "Escuchando"
        } else {
            "Activo"
        }
    } else {
        "En espera"
    };
    surface.draw_text_simple(
        state_lbl,
        "Segoe UI",
        11.0,
        false,
        rect_f(pill_rect.right + 8.0, pill_rect.top, rect.right - 84.0, pill_rect.bottom),
        Rgba::from_rgb(203, 213, 225, 0.85 * alpha_mul),
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );

    let text_area_top = rect.top + pad_y + header_h + 4.0;
    let text_area_bottom = (rect.bottom - pad_y).max(text_area_top + 12.0);
    let avail_h = (text_area_bottom - text_area_top).max(0.0);
    let metrics = compute_max_visible_lines(avail_h, settings.font_size);

    if is_hovered {
        let hint = if is_active {
            format!(
                "{} {}",
                metrics.max_lines,
                if metrics.max_lines == 1 { "línea" } else { "líneas" }
            )
        } else {
            "Clic para activar".to_string()
        };
        surface.draw_text_simple(
            &hint,
            "Segoe UI",
            10.0,
            false,
            rect_f(rect.right - 96.0, pill_rect.top, rect.right - pad_x, pill_rect.bottom),
            Rgba::from_rgb(148, 163, 184, 0.85),
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }

    let viewport = rect_f(
        rect.left + pad_x,
        (text_area_bottom - metrics.viewport_height_px).max(text_area_top),
        (rect.right - pad_x).max(rect.left + pad_x + 40.0),
        text_area_bottom,
    );
    let text_w = (viewport.right - viewport.left).max(40.0);

    let has_text = !transcript.committed_lines.is_empty() || !transcript.interim_text.is_empty();
    if !has_text {
        let ph_size = ((settings.font_size as f32) * 0.78).round().max(13.0);
        let msg = if is_active {
            format!("Listo para subtítulos en {}...", lang.name)
        } else {
            format!("{} (en espera)", lang.name)
        };
        surface.draw_text_simple(
            &msg,
            &settings.font_family,
            ph_size,
            false,
            rect_f(viewport.left, viewport.bottom - metrics.line_height_px, viewport.right, viewport.bottom),
            Rgba::from_rgb(148, 163, 184, 0.75 * alpha_mul),
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        return metrics.max_lines;
    }

    let Some(fmt) = surface.create_text_format(
        &settings.font_family,
        settings.font_size as f32,
        DWRITE_FONT_WEIGHT_NORMAL,
        Some(metrics.line_height_px),
    ) else {
        return metrics.max_lines;
    };

    let mut rows: Vec<(IDWriteTextLayout, String, f32, bool)> = Vec::new();
    let mut used_h = 0.0f32;
    let limit_h = metrics.viewport_height_px + metrics.line_height_px;

    if !transcript.interim_text.is_empty() {
        if let Some(layout) = surface.create_text_layout(&transcript.interim_text, &fmt, text_w, 2000.0) {
            let h = layout_metrics(&layout)
                .map(|m| m.height)
                .unwrap_or(metrics.line_height_px)
                .max(metrics.line_height_px);
            used_h += h;
            rows.push((layout, transcript.interim_text.clone(), h, true));
        }
    }

    for line in transcript.committed_lines.iter().rev() {
        if used_h >= limit_h {
            break;
        }
        if let Some(layout) = surface.create_text_layout(line, &fmt, text_w, 2000.0) {
            let h = layout_metrics(&layout)
                .map(|m| m.height)
                .unwrap_or(metrics.line_height_px)
                .max(metrics.line_height_px);
            used_h += h;
            rows.push((layout, line.clone(), h, false));
        }
    }

    unsafe {
        surface
            .dc
            .PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    let final_brush = surface.brush(Rgba::from_rgb(248, 250, 252, alpha_mul));
    let interim_brush = surface.brush(Rgba::from_rgb(203, 213, 225, 0.80 * alpha_mul));

    let mut cur_bottom = viewport.bottom;
    for (layout, text, h, is_interim) in rows {
        let row_top = cur_bottom - h;
        if let Some(brush) = if is_interim {
            interim_brush.as_ref()
        } else {
            final_brush.as_ref()
        } {
            unsafe {
                surface.dc.DrawTextLayout(
                    Vector2 {
                        X: viewport.left,
                        Y: row_top,
                    },
                    &layout,
                    brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }
        }
        hit_boxes.push(RenderedTextHitBox {
            rect: rect_f(viewport.left, row_top, viewport.right, cur_bottom),
            layout,
            text,
            language: lang_code.to_string(),
            pane: Some(pane_id),
        });
        cur_bottom = row_top;
        if cur_bottom <= viewport.top {
            break;
        }
    }

    unsafe {
        surface.dc.PopAxisAlignedClip();
    }

    metrics.max_lines
}

fn draw_toolbar_icon(
    surface: &D2dSurface,
    action: ToolbarAction,
    r: D2D_RECT_F,
    color: Rgba,
    is_listening: bool,
    layout: SplitLayout,
    always_on_top: bool,
) {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    match action {
        ToolbarAction::TogglePlay => {
            if is_listening {
                // Pause bars
                surface.fill_rounded_rect(rect_f(cx - 4.0, cy - 5.0, cx - 1.5, cy + 5.0), 0.8, color);
                surface.fill_rounded_rect(rect_f(cx + 1.5, cy - 5.0, cx + 4.0, cy + 5.0), 0.8, color);
            } else {
                // Play triangle (drawn with lines)
                surface.draw_line(cx - 3.5, cy - 5.0, cx - 3.5, cy + 5.0, color, 1.8);
                surface.draw_line(cx - 3.5, cy - 5.0, cx + 5.0, cy, color, 1.8);
                surface.draw_line(cx - 3.5, cy + 5.0, cx + 5.0, cy, color, 1.8);
            }
        }
        ToolbarAction::ToggleLayout => {
            surface.stroke_rounded_rect(rect_f(cx - 5.5, cy - 5.0, cx + 5.5, cy + 5.0), 1.5, color, 1.3);
            if layout == SplitLayout::Horizontal {
                // Show icon to switch to vertical (horizontal line)
                surface.draw_line(cx - 5.5, cy, cx + 5.5, cy, color, 1.3);
            } else {
                // Show icon to switch to horizontal (vertical line)
                surface.draw_line(cx, cy - 5.0, cx, cy + 5.0, color, 1.3);
            }
        }
        ToolbarAction::SwapLanguages => {
            // Double arrows ↔
            surface.draw_line(cx - 5.0, cy - 2.5, cx + 5.0, cy - 2.5, color, 1.4);
            surface.draw_line(cx + 2.5, cy - 5.0, cx + 5.0, cy - 2.5, color, 1.4);
            surface.draw_line(cx + 2.5, cy, cx + 5.0, cy - 2.5, color, 1.4);

            surface.draw_line(cx - 5.0, cy + 2.5, cx + 5.0, cy + 2.5, color, 1.4);
            surface.draw_line(cx - 2.5, cy, cx - 5.0, cy + 2.5, color, 1.4);
            surface.draw_line(cx - 2.5, cy + 5.0, cx - 5.0, cy + 2.5, color, 1.4);
        }
        ToolbarAction::Clear => {
            // Trash icon
            surface.draw_line(cx - 5.0, cy - 3.5, cx + 5.0, cy - 3.5, color, 1.4);
            surface.draw_line(cx - 2.0, cy - 5.5, cx + 2.0, cy - 5.5, color, 1.4);
            surface.stroke_rounded_rect(rect_f(cx - 4.0, cy - 3.5, cx + 4.0, cy + 5.5), 1.0, color, 1.3);
            surface.draw_line(cx - 1.3, cy - 1.0, cx - 1.3, cy + 3.2, color, 1.1);
            surface.draw_line(cx + 1.3, cy - 1.0, cx + 1.3, cy + 3.2, color, 1.1);
        }
        ToolbarAction::TogglePin => {
            // Pin glyph
            surface.fill_circle(cx, cy - 2.0, 2.8, color);
            surface.draw_line(cx, cy + 0.5, cx, cy + 6.0, color, 1.5);
            if !always_on_top {
                surface.draw_line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, color, 1.4);
            }
        }
        ToolbarAction::OpenSettings => {
            // Gear-like circle + 4 ticks
            surface.stroke_rounded_rect(rect_f(cx - 3.5, cy - 3.5, cx + 3.5, cy + 3.5), 3.5, color, 1.5);
            surface.draw_line(cx, cy - 6.0, cx, cy - 4.0, color, 1.5);
            surface.draw_line(cx, cy + 4.0, cx, cy + 6.0, color, 1.5);
            surface.draw_line(cx - 6.0, cy, cx - 4.0, cy, color, 1.5);
            surface.draw_line(cx + 4.0, cy, cx + 6.0, cy, color, 1.5);
        }
        ToolbarAction::Close => {
            surface.draw_line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, color, 1.6);
            surface.draw_line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, color, 1.6);
        }
    }
}

fn pt_in_rect(x: f32, y: f32, r: D2D_RECT_F) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

pub fn create_hud_window(
    shared: Arc<AppShared>,
    rx: mpsc::Receiver<AppEvent>,
    initial_settings: AppSettings,
) -> Result<HWND, String> {
    let hinstance = unsafe { GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))? };
    let class_name = to_wide("TerpCaptionsHudWindow");

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: Some(hud_wndproc),
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };

    unsafe {
        RegisterClassExW(&wc);
    }

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let win_w = 820;
    let win_h = 220;
    let x = ((screen_w - win_w) / 2).max(0);
    let y = ((screen_h - win_h) / 2).max(0);

    let mut ex_style = WS_EX_NOREDIRECTIONBITMAP;
    if initial_settings.always_on_top {
        ex_style |= WS_EX_TOPMOST;
    }

    let title = to_wide("terp-captions");
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_MINIMIZEBOX | WS_CLIPCHILDREN | WS_VISIBLE,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW HUD failed: {e}"))?
    };

    enable_rounded_corners(hwnd);
    shared.sink.set_hwnd(hwnd);
    shared
        .main_hwnd
        .store(hwnd.0 as isize, std::sync::atomic::Ordering::SeqCst);

    let _ = hotkeys::register_toggle_shortcut(hwnd, &initial_settings.toggle_hotkey);

    let initial_status = if initial_settings.stt_provider == SttProviderKind::Deepgram
        && initial_settings.deepgram_api_key.trim().is_empty()
    {
        "Configura tu API key o usa Modo Demo".to_string()
    } else {
        "Listo".to_string()
    };

    let state = Box::new(HudState {
        hwnd,
        shared: Arc::clone(&shared),
        rx,
        surface: None,
        settings: initial_settings.clone(),
        transcripts: BilingualTranscripts::default(),
        unified: UnifiedTranscriptState::default(),
        connection_state: ConnectionState::Idle,
        status_message: initial_status,
        audio_level: 0.0,
        is_hovered: false,
        tracking_leave: false,
        hovered_button: None,
        toolbar_buttons: Vec::new(),
        pane_a_rect: D2D_RECT_F::default(),
        pane_b_rect: D2D_RECT_F::default(),
        max_lines: (3, 3),
        text_hit_boxes: Vec::new(),
    });

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    }

    // Auto-start captions unless Deepgram key is missing
    if !(initial_settings.stt_provider == SttProviderKind::Deepgram
        && initial_settings.deepgram_api_key.trim().is_empty())
    {
        let router = Arc::clone(&shared.router);
        shared.rt.spawn(async move {
            let _ = router.start().await;
        });
    }

    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }

    Ok(hwnd)
}

unsafe extern "system" fn hud_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HudState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_APP_EVENT => {
            state.process_events();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            state.render();
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            state.invalidate();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOACTIVATE,
            );
            state.invalidate();
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let scale = window_dpi(hwnd) / 96.0;
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            info.ptMinTrackSize.x = (360.0 * scale).round() as i32;
            info.ptMinTrackSize.y = (110.0 * scale).round() as i32;
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = ScreenToClient(hwnd, &mut pt);

            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let scale = window_dpi(hwnd) / 96.0;
            let x = pt.x as f32 / scale;
            let y = pt.y as f32 / scale;
            let w = (rc.right - rc.left) as f32 / scale;
            let h = (rc.bottom - rc.top) as f32 / scale;

            let left = x < RESIZE_BORDER_DIP;
            let right = x > w - RESIZE_BORDER_DIP;
            let top = y < RESIZE_BORDER_DIP;
            let bottom = y > h - RESIZE_BORDER_DIP;

            if top && left || (x < CORNER_RESIZE_DIP && y < CORNER_RESIZE_DIP) {
                return LRESULT(HTTOPLEFT as isize);
            }
            if top && right || (x > w - CORNER_RESIZE_DIP && y < CORNER_RESIZE_DIP) {
                return LRESULT(HTTOPRIGHT as isize);
            }
            if bottom && left || (x < CORNER_RESIZE_DIP && y > h - CORNER_RESIZE_DIP) {
                return LRESULT(HTBOTTOMLEFT as isize);
            }
            if bottom && right || (x > w - CORNER_RESIZE_DIP && y > h - CORNER_RESIZE_DIP) {
                return LRESULT(HTBOTTOMRIGHT as isize);
            }
            if left {
                return LRESULT(HTLEFT as isize);
            }
            if right {
                return LRESULT(HTRIGHT as isize);
            }
            if top {
                return LRESULT(HTTOP as isize);
            }
            if bottom {
                return LRESULT(HTBOTTOM as isize);
            }

            if y < TOOLBAR_HEIGHT {
                // Keep buttons clickable as client area; drag anywhere else on toolbar
                let over_button = state
                    .toolbar_buttons
                    .iter()
                    .any(|b| pt_in_rect(x, y, b.rect));
                if !over_button {
                    return LRESULT(HTCAPTION as isize);
                }
            }

            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            if !state.is_hovered {
                state.is_hovered = true;
                state.invalidate();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                state.tracking_leave = true;
            }
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = window_dpi(hwnd) / 96.0;
            let dip_x = x / scale;
            let dip_y = y / scale;

            let new_hov_btn = state
                .toolbar_buttons
                .iter()
                .find(|b| pt_in_rect(dip_x, dip_y, b.rect))
                .map(|b| b.action);

            let changed = !state.is_hovered || state.hovered_button != new_hov_btn;
            state.is_hovered = true;
            state.hovered_button = new_hov_btn;
            if changed {
                state.invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            state.is_hovered = false;
            state.hovered_button = None;
            state.invalidate();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = window_dpi(hwnd) / 96.0;
            state.handle_left_click(x / scale, y / scale);
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            state.handle_right_click(x, y);
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_TOGGLE_ID {
                let router = Arc::clone(&state.shared.router);
                state.shared.rt.spawn(async move {
                    if router.toggle_active_pane().await.is_ok() {
                        let cur = router.get_settings();
                        let _ = save_settings(&cur);
                    }
                });
            }
            LRESULT(0)
        }
        WM_COMMAND => DefWindowProcW(hwnd, msg, wparam, lparam),
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            hotkeys::unregister_toggle_shortcut(hwnd);
            close_settings_window();
            close_translator_window();
            state.shared.router.shutdown();
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
