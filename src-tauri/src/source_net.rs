use std::sync::OnceLock;
use std::time::Duration;

type Headers<'a> = &'a [(&'static str, String)];

fn client() -> Result<reqwest::Client, String> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    let built = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())
        .user_agent("pob-redux/0.1 Path of Building").timeout(Duration::from_secs(15))
        .build().map_err(network)?;
    let _ = CLIENT.set(built.clone());
    Ok(built)
}

fn network(e: reqwest::Error) -> String {
    format!("source_network:{e}")
}

pub(crate) async fn fetch(raw: &str, max: usize) -> Result<(String, String), String> {
    request(raw, None, &[], max).await
}

pub(crate) async fn post_json(raw: &str, body: serde_json::Value, headers: Headers<'_>, max: usize) -> Result<String, String> {
    request(raw, Some(body), headers, max).await.map(|(_, text)| text)
}

async fn request(raw: &str, body: Option<serde_json::Value>, headers: Headers<'_>, max: usize) -> Result<(String, String), String> {
    tokio::time::timeout(Duration::from_secs(20), async {
        let r = send(&client()?, raw, body, headers).await?;
        read(r, max.min(4 << 20)).await
    }).await.map_err(|_| "source_timeout".to_string())?
}

async fn send(client: &reqwest::Client, raw: &str, body: Option<serde_json::Value>, headers: Headers<'_>) -> Result<reqwest::Response, String> {
    let mut request = if let Some(body) = body {
        client.post(raw).header("content-type", "application/json").body(body.to_string())
    } else { client.get(raw) };
    for (name, value) in headers { request = request.header(*name, value); }
    request.send().await.map_err(network)
}

async fn read(mut r: reqwest::Response, max: usize) -> Result<(String, String), String> {
    if !r.status().is_success() {
        return Err(format!("source_http:{}", r.status().as_u16()));
    }
    let kind = r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|s| s.to_str().ok()).unwrap_or("")
        .split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if !text_kind(&kind) {
        return Err("source_not_text".into());
    }
    if r.content_length().is_some_and(|n| n > max as u64) { return Err("source_too_large".into()); }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(network)? {
        if bytes.len() + chunk.len() > max { return Err("source_too_large".into()); }
        bytes.extend_from_slice(&chunk);
    }
    let body = String::from_utf8(bytes).map_err(|_| "source_not_text")?;
    if body.contains('\0') { return Err("source_not_text".into()); }
    Ok((kind, body))
}

fn text_kind(kind: &str) -> bool {
    matches!(kind, "text/plain" | "text/html" | "text/markdown" | "application/json" | "application/xml" | "text/xml" | "application/atom+xml" | "application/rss+xml")
        || (kind.starts_with("application/") && kind.ends_with("+json"))
}

pub(crate) fn site_message(site: &str, error: String) -> String {
    let message = match error.as_str() {
        "source_timeout" => "the request timed out".to_string(),
        "source_too_large" => "the response is too large".to_string(),
        "source_not_text" => format!("{site} returned something other than text"),
        e => if let Some(reason) = e.strip_prefix("source_network:") {
            format!("could not connect ({reason})")
        } else {
            match e.strip_prefix("source_http:").and_then(|c| c.parse::<u16>().ok()).and_then(|c| reqwest::StatusCode::from_u16(c).ok()) {
                Some(status) => return format!("{site} returned HTTP {status}"),
                None => return error,
            }
        },
    };
    if message.starts_with(site) { message } else { format!("{site}: {message}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_messages_and_json_kinds() {
        assert_eq!(site_message("Maxroll", "source_http:403".into()), "Maxroll returned HTTP 403 Forbidden");
        assert_eq!(site_message("Mobalytics", "source_timeout".into()), "Mobalytics: the request timed out");
        assert_eq!(site_message("Mobalytics", "source_network:error sending request for url (https://mobalytics.gg/)".into()),
            "Mobalytics: could not connect (error sending request for url (https://mobalytics.gg/))");
        assert_eq!(site_message("Maxroll", "source_too_large".into()), "Maxroll: the response is too large");
        assert_eq!(site_message("Maxroll", "source_not_text".into()), "Maxroll returned something other than text");
        assert_eq!(site_message("Maxroll", "Maxroll has nothing".into()), "Maxroll has nothing");
        assert!(text_kind("application/json") && text_kind("application/graphql-response+json"));
        assert!(!text_kind("application/octet-stream") && !text_kind("image/png"));
    }

    #[tokio::test]
    async fn network_errors_keep_the_reason() {
        pob_engine::install_tls_provider();
        let error = fetch("not a url", 1024).await.unwrap_err();
        assert_eq!(site_message("Maxroll", error), "Maxroll: could not connect (builder error)");
    }
}
