//! Trade searches in an app window that shows the official trade page.

use std::cmp::Ordering;
use std::sync::Mutex;

use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "trade";

static REQUESTED: Mutex<Option<Url>> = Mutex::new(None);

/// pathofexile.com's login returns to the bare league page and drops the search, so reopen it once.
fn restore_search(window: &tauri::WebviewWindow, loaded: &Url) {
    if !matches!(loaded.host_str(), Some("www.pathofexile.com" | "pathofexile2.com" | "www.pathofexile2.com")) || !loaded.path().starts_with("/trade") {
        return;
    }
    let Some(requested) = REQUESTED.lock().unwrap().take() else { return };
    if lost_search(loaded, &requested) {
        let _ = window.navigate(requested);
    }
}

fn lost_search(loaded: &Url, requested: &Url) -> bool {
    let depth = |url: &Url| url.path_segments().map_or(0, |s| s.filter(|s| !s.is_empty()).count());
    match depth(loaded).cmp(&depth(requested)) {
        Ordering::Less => true,
        Ordering::Equal => loaded.query().is_none() && requested.query().is_some(),
        Ordering::Greater => false,
    }
}

fn trade_url(url: &str) -> Result<Url, String> {
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let path = url.path();
    let trade = url.scheme() == "https"
        && url.port().is_none()
        && match url.host_str() {
            Some("www.pathofexile.com") => path.starts_with("/trade2/") || path.starts_with("/trade/"),
            Some("pathofexile2.com" | "www.pathofexile2.com") => path.starts_with("/trade/"),
            _ => false,
        };
    if trade {
        Ok(url)
    } else {
        Err(format!("not a Path of Exile trade search: {url}"))
    }
}

#[cfg(test)]
mod tests {
    use super::{lost_search, trade_url};
    use tauri::Url;

    #[test]
    fn spots_a_login_that_dropped_the_search() {
        let lost = |loaded: &str, requested: &str| lost_search(&Url::parse(loaded).unwrap(), &Url::parse(requested).unwrap());
        let poe1 = "https://www.pathofexile.com/trade/search/Standard";
        let poe2 = "https://pathofexile2.com/trade/search/poe2/Standard";
        assert!(lost(poe1, &format!("{poe1}/H4sI")));
        assert!(lost(poe2, &format!("{poe2}/H4sI")));
        assert!(lost(poe1, &format!("{poe1}?q=%7B%7D")));
        assert!(!lost(&format!("{poe1}/abc123"), &format!("{poe1}/H4sI")));
        assert!(!lost(&format!("{poe1}/abc123"), &format!("{poe1}?q=%7B%7D")));
        assert!(!lost(&format!("{poe2}/H4sI"), &format!("{poe2}/H4sI")));
    }

    #[test]
    fn accepts_both_trade_sites() {
        assert!(trade_url("https://pathofexile2.com/trade/search/poe2/Standard?q=%7B%7D").is_ok());
        assert!(trade_url("https://www.pathofexile2.com/trade/search/poe2/Standard/abc").is_ok());
        assert!(trade_url("https://www.pathofexile.com/trade2/search/poe2/Standard/abc").is_ok());
        assert!(trade_url("https://www.pathofexile.com/trade/search/Standard/abc").is_ok());
    }

    #[test]
    fn rejects_other_pages_and_hosts() {
        assert!(trade_url("https://pathofexile2.com/trade2/search/poe2/Standard").is_err());
        assert!(trade_url("https://pathofexile2.com/my-account").is_err());
        assert!(trade_url("http://pathofexile2.com/trade/search/poe2/Standard").is_err());
        assert!(trade_url("https://pathofexile2.com:8443/trade/search/poe2/Standard").is_err());
        assert!(trade_url("https://pathofexile2.com.example.com/trade/search/poe2/Standard").is_err());
    }
}

#[tauri::command]
pub async fn trade_window_open(app: AppHandle, url: String) -> Result<(), String> {
    let url = trade_url(&url)?;
    *REQUESTED.lock().unwrap() = Some(url.clone());
    if let Some(window) = app.get_webview_window(LABEL) {
        window.navigate(url).map_err(|e| e.to_string())?;
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }
    let opener = app.clone();
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url))
        .title("Trade")
        .inner_size(1280.0, 900.0)
        .min_inner_size(720.0, 480.0)
        .on_navigation(|url| url.scheme() == "https")
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                restore_search(&window, payload.url());
            }
        })
        .on_new_window(move |url, _| {
            let _ = crate::browser::open(&opener, url.as_str());
            NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn close(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
    }
}
