use crate::config::{AppSettings, PaneId};
use crate::stt::{StatusPayload, TranscriptPayload};
use crate::translate::TranslationResult;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Arc};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_EVENT: u32 = WM_APP + 1;

#[derive(Debug, Clone)]
pub enum AppEvent {
    Transcript(TranscriptPayload),
    Status(StatusPayload),
    ActivePaneChanged {
        active_pane: PaneId,
        language: String,
    },
    AudioLevel(f32),
    SettingsUpdated(AppSettings),
    TranslationDone {
        request_id: u64,
        result: Result<TranslationResult, String>,
    },
}

#[derive(Clone)]
pub struct EventSink {
    tx: mpsc::Sender<AppEvent>,
    hwnd: Arc<AtomicIsize>,
}

impl EventSink {
    pub fn channel() -> (Self, mpsc::Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx,
                hwnd: Arc::new(AtomicIsize::new(0)),
            },
            rx,
        )
    }

    pub fn set_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::SeqCst);
    }

    pub fn emit(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        let raw = self.hwnd.load(Ordering::SeqCst);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
