pub mod audio;
pub mod config;
pub mod events;
pub mod hotkeys;
pub mod state;
pub mod stt;
pub mod translate;
pub mod ui;

use crate::config::load_settings;
use crate::events::EventSink;
use crate::stt::router::CaptionRouter;
use crate::translate::offline::OfflineDictionary;
use crate::ui::hud_window::{create_hud_window, AppShared};
use std::sync::atomic::AtomicIsize;
use std::sync::Arc;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, TranslateMessage, MSG,
};

pub fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_BAR_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
    }

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio runtime"),
    );

    let initial_settings = load_settings();
    let (sink, rx) = EventSink::channel();
    let router = Arc::new(CaptionRouter::new(sink.clone(), initial_settings.clone()));
    let offline_dict = Arc::new(OfflineDictionary::new());

    let shared = Arc::new(AppShared {
        rt,
        router: Arc::clone(&router),
        offline_dict,
        sink,
        main_hwnd: AtomicIsize::new(0),
    });

    create_hud_window(shared, rx, initial_settings)
        .expect("Failed to create terp-captions native HUD window");

    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        router.shutdown();
        CoUninitialize();
    }
}
