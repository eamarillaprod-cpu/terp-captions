use crate::config::TranslationProviderKind;
use crate::events::AppEvent;
use crate::state::get_language_meta;
use crate::translate::online::translate_free_api;
use crate::translate::{TranslationQuery, TranslationResult};
use crate::ui::clipboard::copy_text_to_clipboard;
use crate::ui::hud_window::AppShared;
use crate::ui::{enable_dark_titlebar, to_wide, window_dpi};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT, DT_NOPREFIX,
    DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, LoadCursorW, MoveWindow,
    PostMessageW, RegisterClassExW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL,
    CBN_SELCHANGE, CBS_DROPDOWNLIST, CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_USERDATA, HMENU,
    IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN, SW_RESTORE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONUP,
    WM_MOUSEWHEEL, WM_PAINT, WM_SETFONT, WM_SIZE, WNDCLASSEXW, WS_BORDER, WS_CHILD, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};

static TRANSLATOR_HWND: AtomicIsize = AtomicIsize::new(0);
static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);
static PENDING_RESULT: Mutex<Option<(u64, Result<TranslationResult, String>)>> = Mutex::new(None);
static PENDING_QUERY: Mutex<Option<TranslationQuery>> = Mutex::new(None);

const WM_TRANSLATION_READY: u32 = WM_APP + 20;
const WM_NEW_QUERY: u32 = WM_APP + 21;

const ID_SWAP_DIR_BTN: usize = 2001;
const ID_PROV_COMBO: usize = 2002;
const ID_QUERY_EDIT: usize = 2003;
const ID_SEARCH_BTN: usize = 2004;

enum ClickTarget {
    CopyText(String),
    SearchSuggestion(String),
}

struct HitItem {
    rect: RECT,
    action: ClickTarget,
}

struct TranslatorState {
    hwnd: HWND,
    shared: Arc<AppShared>,
    source_lang: String,
    target_lang: String,
    provider: TranslationProviderKind,
    active_req_id: u64,
    loading: bool,
    result: Option<TranslationResult>,
    error_msg: Option<String>,
    copied_notice: Option<String>,
    scroll_y: i32,
    content_height: i32,
    hit_items: Vec<HitItem>,
    bg_brush: HBRUSH,
    edit_brush: HBRUSH,
    font_normal: HFONT,
    font_bold: HFONT,
    font_large: HFONT,
    swap_btn: HWND,
    prov_combo: HWND,
    query_edit: HWND,
    search_btn: HWND,
}

impl TranslatorState {
    fn update_direction_label(&self) {
        let s = get_language_meta(&self.source_lang);
        let d = get_language_meta(&self.target_lang);
        let lbl = to_wide(&format!("{} ⇄ {}", s.short_label, d.short_label));
        unsafe {
            let _ = SetWindowTextW(self.swap_btn, PCWSTR(lbl.as_ptr()));
        }
    }

    fn run_translate(&mut self, text: String) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            self.loading = false;
            self.result = None;
            self.error_msg = None;
            self.invalidate();
            return;
        }
        let req_id = NEXT_REQ_ID.fetch_add(1, Ordering::SeqCst);
        self.active_req_id = req_id;
        self.loading = true;
        self.error_msg = None;
        self.copied_notice = None;
        self.scroll_y = 0;
        self.invalidate();

        let src = self.source_lang.clone();
        let dst = self.target_lang.clone();
        let prov = self.provider;
        let dict = Arc::clone(&self.shared.offline_dict);
        let sink = self.shared.sink.clone();

        self.shared.rt.spawn(async move {
            let res = match prov {
                TranslationProviderKind::Offline => {
                    tokio::task::spawn_blocking(move || dict.lookup(&trimmed, &src, &dst))
                        .await
                        .map_err(|e| format!("Translation task failed: {e}"))
                        .and_then(|r| r)
                }
                TranslationProviderKind::FreeApi => translate_free_api(&trimmed, &src, &dst, &dict).await,
            };
            sink.emit(AppEvent::TranslationDone {
                request_id: req_id,
                result: res,
            });
        });
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }

    fn layout_controls(&self) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let w = (rc.right - rc.left).max(320);
        let scale = window_dpi(self.hwnd) / 96.0;
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let pad = s(14);
        unsafe {
            let _ = MoveWindow(self.swap_btn, pad, s(10), s(96), s(26), true);
            let _ = MoveWindow(self.prov_combo, w - pad - s(130), s(10), s(130), s(100), true);
            let btn_w = s(86);
            let edit_w = (w - pad * 2 - btn_w - s(8)).max(120);
            let _ = MoveWindow(self.query_edit, pad, s(46), edit_w, s(26), true);
            let _ = MoveWindow(self.search_btn, pad + edit_w + s(8), s(46), btn_w, s(26), true);
        }
    }

    fn paint(&mut self, hdc: HDC) {
        self.hit_items.clear();

        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
            FillRect(hdc, &rc, self.bg_brush);
            SetBkMode(hdc, TRANSPARENT);
        }

        let scale = window_dpi(self.hwnd) / 96.0;
        let s = |v: i32| ((v as f32) * scale).round() as i32;
        let pad = s(14);
        let top_area = s(86);
        let avail_w = (rc.right - pad * 2).max(160);

        let mut y = top_area - self.scroll_y;

        if let Some(notice) = &self.copied_notice {
            let r = RECT {
                left: pad,
                top: y,
                right: pad + avail_w,
                bottom: y + s(20),
            };
            draw_text(hdc, self.font_bold, COLORREF(0x0099D334), notice, r);
            y += s(22);
        }

        if self.loading {
            let r = RECT {
                left: pad,
                top: y + s(16),
                right: pad + avail_w,
                bottom: y + s(40),
            };
            draw_text(hdc, self.font_normal, COLORREF(0x00B8A394), "Buscando traducción...", r);
            self.content_height = s(80);
            return;
        }

        if let Some(err) = &self.error_msg {
            let card = RECT {
                left: pad,
                top: y,
                right: pad + avail_w,
                bottom: y + s(44),
            };
            draw_card(hdc, card, COLORREF(0x00241A3B), COLORREF(0x005E3F9F));
            draw_text(
                hdc,
                self.font_normal,
                COLORREF(0x00C2B5FE),
                err,
                inset_rect(card, s(10), s(8)),
            );
            self.content_height = s(80);
            return;
        }

        let Some(res) = self.result.clone() else {
            let r = RECT {
                left: pad,
                top: y + s(16),
                right: pad + avail_w,
                bottom: y + s(40),
            };
            draw_text(
                hdc,
                self.font_normal,
                COLORREF(0x00B8A394),
                "Escribe una palabra o frase y presiona Traducir.",
                r,
            );
            self.content_height = s(60);
            return;
        };

        // Provider caption
        draw_text(
            hdc,
            self.font_normal,
            COLORREF(0x00B8A394),
            &res.provider_used,
            RECT {
                left: pad,
                top: y,
                right: pad + avail_w,
                bottom: y + s(18),
            },
        );
        y += s(22);

        // Primary translations
        for item in &res.primary {
            let mut subtitle = String::new();
            if let Some(pos) = &item.pos {
                subtitle.push_str(&format!("[{pos}] "));
            }
            if let Some(note) = &item.note {
                subtitle.push_str(note);
            }
            let card_h = if subtitle.is_empty() { s(44) } else { s(62) };
            let card = RECT {
                left: pad,
                top: y,
                right: pad + avail_w,
                bottom: y + card_h,
            };
            if card.bottom >= top_area && card.top <= rc.bottom {
                draw_card(hdc, card, COLORREF(0x003B2814), COLORREF(0x008A5E2B));
                draw_text(
                    hdc,
                    self.font_large,
                    COLORREF(0x00FCFAF8),
                    &item.text,
                    RECT {
                        left: card.left + s(12),
                        top: card.top + s(8),
                        right: card.right - s(12),
                        bottom: card.top + s(32),
                    },
                );
                if !subtitle.is_empty() {
                    draw_text(
                        hdc,
                        self.font_normal,
                        COLORREF(0x00B8A394),
                        &subtitle,
                        RECT {
                            left: card.left + s(12),
                            top: card.top + s(34),
                            right: card.right - s(12),
                            bottom: card.bottom - s(6),
                        },
                    );
                }
                self.hit_items.push(HitItem {
                    rect: card,
                    action: ClickTarget::CopyText(item.text.clone()),
                });
            }
            y += card_h + s(8);
        }

        // Alternatives
        if !res.alternatives.is_empty() {
            draw_text(
                hdc,
                self.font_bold,
                COLORREF(0x00B8A394),
                "ALTERNATIVAS Y EQUIVALENCIAS (clic para copiar)",
                RECT {
                    left: pad,
                    top: y + s(4),
                    right: pad + avail_w,
                    bottom: y + s(22),
                },
            );
            y += s(24);

            for item in &res.alternatives {
                let mut line = String::new();
                if let Some(n) = &item.note {
                    line.push_str(&format!("{n}: "));
                }
                line.push_str(&item.text);
                if let Some(p) = &item.pos {
                    line.push_str(&format!(" ({p})"));
                }
                let card_h = s(32);
                let card = RECT {
                    left: pad,
                    top: y,
                    right: pad + avail_w,
                    bottom: y + card_h,
                };
                if card.bottom >= top_area && card.top <= rc.bottom {
                    draw_card(hdc, card, COLORREF(0x00261D17), COLORREF(0x0045382F));
                    draw_text(
                        hdc,
                        self.font_normal,
                        COLORREF(0x00F0E8E2),
                        &line,
                        inset_rect(card, s(10), s(7)),
                    );
                    self.hit_items.push(HitItem {
                        rect: card,
                        action: ClickTarget::CopyText(item.text.clone()),
                    });
                }
                y += card_h + s(6);
            }
        }

        if let Some(warn) = &res.warning {
            let card_h = s(42);
            let card = RECT {
                left: pad,
                top: y + s(4),
                right: pad + avail_w,
                bottom: y + s(4) + card_h,
            };
            if card.bottom >= top_area && card.top <= rc.bottom {
                draw_card(hdc, card, COLORREF(0x0014253B), COLORREF(0x002B649E));
                draw_text(
                    hdc,
                    self.font_normal,
                    COLORREF(0x008AE6FD),
                    warn,
                    inset_rect(card, s(10), s(8)),
                );
            }
            y += card_h + s(12);
        }

        if !res.suggestions.is_empty() {
            draw_text(
                hdc,
                self.font_bold,
                COLORREF(0x00B8A394),
                "SUGERENCIAS CERCANAS",
                RECT {
                    left: pad,
                    top: y + s(4),
                    right: pad + avail_w,
                    bottom: y + s(22),
                },
            );
            y += s(24);
            let mut sx = pad;
            let pill_h = s(26);
            for sug in &res.suggestions {
                let pill_w = s((sug.chars().count() as i32 * 8 + 20).clamp(60, 200));
                if sx + pill_w > pad + avail_w {
                    sx = pad;
                    y += pill_h + s(6);
                }
                let card = RECT {
                    left: sx,
                    top: y,
                    right: sx + pill_w,
                    bottom: y + pill_h,
                };
                if card.bottom >= top_area && card.top <= rc.bottom {
                    draw_card(hdc, card, COLORREF(0x00261D17), COLORREF(0x00524236));
                    draw_text(
                        hdc,
                        self.font_normal,
                        COLORREF(0x00F0E8E2),
                        sug,
                        inset_rect(card, s(8), s(4)),
                    );
                    self.hit_items.push(HitItem {
                        rect: card,
                        action: ClickTarget::SearchSuggestion(sug.clone()),
                    });
                }
                sx += pill_w + s(6);
            }
            y += pill_h + s(12);
        }

        self.content_height = (y + self.scroll_y - top_area).max(0);
    }
}

pub fn dispatch_translation_done(request_id: u64, result: Result<TranslationResult, String>) {
    *PENDING_RESULT.lock().unwrap() = Some((request_id, result));
    let raw = TRANSLATOR_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(raw as *mut _)),
                WM_TRANSLATION_READY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

pub fn close_translator_window() {
    let raw = TRANSLATOR_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(raw as *mut _));
        }
    }
}

pub fn open_or_focus_translator_window(
    parent: HWND,
    shared: Arc<AppShared>,
    query: TranslationQuery,
) {
    let existing = TRANSLATOR_HWND.load(Ordering::SeqCst);
    if existing != 0 {
        *PENDING_QUERY.lock().unwrap() = Some(query);
        let hwnd = HWND(existing as *mut _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = PostMessageW(Some(hwnd), WM_NEW_QUERY, WPARAM(0), LPARAM(0));
        }
        return;
    }

    let Ok(hinstance) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let class_name = to_wide("TerpCaptionsTranslatorWindow");
    let bg_brush = unsafe { CreateSolidBrush(COLORREF(0x001C130F)) };
    let edit_brush = unsafe { CreateSolidBrush(COLORREF(0x002A1E15)) };

    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(translator_wndproc),
        hInstance: hinstance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: bg_brush,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let dpi = window_dpi(parent);
    let scale = dpi / 96.0;
    let s = |v: i32| ((v as f32) * scale).round() as i32;

    let win_w = s(460);
    let win_h = s(420);
    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let x = ((screen_w - win_w) / 2).max(0);
    let y = ((screen_h - win_h) / 2).max(0);

    let title = to_wide("Traducción — terp-captions");
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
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
        unsafe {
            let _ = DeleteObject(bg_brush.into());
            let _ = DeleteObject(edit_brush.into());
        }
        return;
    };

    enable_dark_titlebar(hwnd);
    TRANSLATOR_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

    let font_normal = create_font(s(14), false);
    let font_bold = create_font(s(12), true);
    let font_large = create_font(s(17), true);

    let swap_btn = create_btn(hwnd, ID_SWAP_DIR_BTN, "EN ⇄ ES", font_bold);
    let prov_combo = create_prov_combo(hwnd, ID_PROV_COMBO, font_normal);
    let query_edit = create_query_edit(hwnd, ID_QUERY_EDIT, &query.text, font_normal);
    let search_btn = create_btn(hwnd, ID_SEARCH_BTN, "Traducir", font_bold);

    let initial_prov = shared.router.get_settings().translation_provider;
    unsafe {
        SendMessageW(
            prov_combo,
            CB_SETCURSEL,
            Some(WPARAM(if initial_prov == TranslationProviderKind::Offline { 0 } else { 1 })),
            Some(LPARAM(0)),
        );
    }

    let mut state = Box::new(TranslatorState {
        hwnd,
        shared,
        source_lang: query.source_lang,
        target_lang: query.target_lang,
        provider: initial_prov,
        active_req_id: 0,
        loading: false,
        result: None,
        error_msg: None,
        copied_notice: None,
        scroll_y: 0,
        content_height: 0,
        hit_items: Vec::new(),
        bg_brush,
        edit_brush,
        font_normal,
        font_bold,
        font_large,
        swap_btn,
        prov_combo,
        query_edit,
        search_btn,
    });

    state.update_direction_label();
    state.layout_controls();
    state.run_translate(query.text);

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
    }
}

unsafe extern "system" fn translator_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TranslatorState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(0x00F1E8E2));
            SetBkColor(hdc, COLORREF(0x001C130F));
            LRESULT(state.bg_brush.0 as isize)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = HDC(wparam.0 as *mut _);
            SetTextColor(hdc, COLORREF(0x00F8FAFC));
            SetBkColor(hdc, COLORREF(0x002A1E15));
            LRESULT(state.edit_brush.0 as isize)
        }
        WM_SIZE => {
            state.layout_controls();
            state.invalidate();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            state.paint(hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let view_h = (rc.bottom - 90).max(60);
            let max_scroll = (state.content_height - view_h).max(0);
            state.scroll_y = (state.scroll_y - delta / 3).clamp(0, max_scroll);
            state.invalidate();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut clicked: Option<ClickTarget> = None;
            for item in &state.hit_items {
                if x >= item.rect.left
                    && x <= item.rect.right
                    && y >= item.rect.top
                    && y <= item.rect.bottom
                {
                    clicked = Some(match &item.action {
                        ClickTarget::CopyText(t) => ClickTarget::CopyText(t.clone()),
                        ClickTarget::SearchSuggestion(s) => ClickTarget::SearchSuggestion(s.clone()),
                    });
                    break;
                }
            }
            if let Some(action) = clicked {
                match action {
                    ClickTarget::CopyText(text) => {
                        let _ = copy_text_to_clipboard(hwnd, &text);
                        state.copied_notice = Some(format!("✓ Copiado: \"{text}\""));
                        state.invalidate();
                    }
                    ClickTarget::SearchSuggestion(sug) => {
                        let w = to_wide(&sug);
                        let _ = SetWindowTextW(state.query_edit, PCWSTR(w.as_ptr()));
                        state.run_translate(sug);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            if vk == VK_ESCAPE.0 as u32 {
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            } else if vk == VK_RETURN.0 as u32 {
                let txt = get_edit_text(state.query_edit);
                state.run_translate(txt);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as usize;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_SWAP_DIR_BTN => {
                    std::mem::swap(&mut state.source_lang, &mut state.target_lang);
                    state.update_direction_label();
                    let txt = get_edit_text(state.query_edit);
                    state.run_translate(txt);
                }
                ID_PROV_COMBO if code == CBN_SELCHANGE => {
                    let sel = SendMessageW(state.prov_combo, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0;
                    state.provider = if sel == 0 {
                        TranslationProviderKind::Offline
                    } else {
                        TranslationProviderKind::FreeApi
                    };
                    let txt = get_edit_text(state.query_edit);
                    state.run_translate(txt);
                }
                ID_SEARCH_BTN => {
                    let txt = get_edit_text(state.query_edit);
                    state.run_translate(txt);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRANSLATION_READY => {
            if let Some((req_id, res)) = PENDING_RESULT.lock().unwrap().take() {
                if req_id == state.active_req_id {
                    state.loading = false;
                    match res {
                        Ok(r) => {
                            state.result = Some(r);
                            state.error_msg = None;
                        }
                        Err(e) => {
                            state.result = None;
                            state.error_msg = Some(e);
                        }
                    }
                    state.invalidate();
                }
            }
            LRESULT(0)
        }
        WM_NEW_QUERY => {
            if let Some(q) = PENDING_QUERY.lock().unwrap().take() {
                state.source_lang = q.source_lang;
                state.target_lang = q.target_lang;
                state.update_direction_label();
                let w = to_wide(&q.text);
                let _ = SetWindowTextW(state.query_edit, PCWSTR(w.as_ptr()));
                state.run_translate(q.text);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            TRANSLATOR_HWND.store(0, Ordering::SeqCst);
            let _ = DeleteObject(state.bg_brush.into());
            let _ = DeleteObject(state.edit_brush.into());
            let _ = DeleteObject(state.font_normal.into());
            let _ = DeleteObject(state.font_bold.into());
            let _ = DeleteObject(state.font_large.into());
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_font(height: i32, bold: bool) -> HFONT {
    let face = to_wide("Segoe UI");
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            if bold { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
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

fn create_btn(parent: HWND, id: usize, text: &str, font: HFONT) -> HWND {
    let cls = to_wide("BUTTON");
    let txt = to_wide(text);
    let h = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
            PCWSTR(txt.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            0,
            0,
            80,
            24,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap_or_default()
    };
    unsafe {
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    }
    h
}

fn create_prov_combo(parent: HWND, id: usize, font: HFONT) -> HWND {
    let cls = to_wide("COMBOBOX");
    let h = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            0,
            0,
            120,
            100,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap_or_default()
    };
    unsafe {
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let l1 = to_wide("Offline");
        let l2 = to_wide("API Gratis");
        SendMessageW(h, CB_ADDSTRING, Some(WPARAM(0)), Some(LPARAM(l1.as_ptr() as isize)));
        SendMessageW(h, CB_ADDSTRING, Some(WPARAM(0)), Some(LPARAM(l2.as_ptr() as isize)));
    }
    h
}

fn create_query_edit(parent: HWND, id: usize, text: &str, font: HFONT) -> HWND {
    let cls = to_wide("EDIT");
    let txt = to_wide(text);
    let h = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
            PCWSTR(txt.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            200,
            24,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap_or_default()
    };
    unsafe {
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    }
    h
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

fn draw_card(hdc: HDC, r: RECT, fill: COLORREF, border: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, brush.into());
        let old_p = SelectObject(hdc, pen.into());
        let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, 10, 10);
        SelectObject(hdc, old_b);
        SelectObject(hdc, old_p);
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(pen.into());
    }
}

fn draw_text(hdc: HDC, font: HFONT, color: COLORREF, text: &str, mut r: RECT) {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let old_f = SelectObject(hdc, font.into());
        SetTextColor(hdc, color);
        let _ = DrawTextW(hdc, &mut wide, &mut r, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(hdc, old_f);
    }
}

fn inset_rect(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: r.left + dx,
        top: r.top + dy,
        right: r.right - dx,
        bottom: r.bottom - dy,
    }
}
