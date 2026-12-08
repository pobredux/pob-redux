use tauri::WebviewWindow;

// Tauri 2.13 adds browser_accelerator_keys(false); until we can move to it, set WebView2's flag directly.
pub fn disable_browser_keys(window: &WebviewWindow) {
    #[cfg(all(windows, not(debug_assertions)))]
    let _ = window.with_webview(|webview| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
        use windows_core::Interface;
        let settings = webview
            .controller()
            .CoreWebView2()
            .and_then(|core| core.Settings())
            .and_then(|s| s.cast::<ICoreWebView2Settings3>());
        if let Ok(settings) = settings {
            let _ = settings.SetAreBrowserAcceleratorKeysEnabled(false);
        }
    });
    #[cfg(any(not(windows), debug_assertions))]
    let _ = window;
}
