//! Mobalytics build pages. The site's "Download Build File" button asks its
//! GraphQL API for one Build Planner file per variant and zips them in the
//! browser; the API answers unauthenticated requests, so the files are taken
//! straight from it here and the zip never enters the picture. PoE1 pages
//! have no Build Planner files, only the author's PoB code.
//!
//! Cloudflare fronts the API and rejects clients whose TLS handshake does not
//! match the browser their User-Agent claims to be. The app's own honest UA
//! passes; a spoofed browser UA does not.

use crate::game::Game;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const BY_SLUG: &str = "query PobReduxDocumentBySlug($input: Poe2UserGeneratedDocumentInputBySlug!) { poe2 { documents { userGeneratedDocumentBySlug(input: $input) { error errorMessage data { id data { pobCode buildVariants { values { id } } } } } } } }";
const BY_SLUG_POE1: &str = "query PobReduxDocumentBySlug($input: PoeUserGeneratedDocumentInputBySlug!) { poe { documents { userGeneratedDocumentBySlug(input: $input) { error errorMessage data { id data { pobCode } } } } } }";
const BY_AUTHOR: &str = "query PobReduxDocumentByAuthor($input: NgfUserGeneratedDocumentInputBySlugifiedNameV2!) { poe2 { documents { userGeneratedDocumentBySlugifiedNameV2(input: $input) { error errorMessage data { id data { pobCode buildVariants { values { id } } } } } } } }";
const BY_AUTHOR_POE1: &str = "query PobReduxDocumentByAuthor($input: NgfUserGeneratedDocumentInputBySlugifiedNameV2!) { poe { documents { userGeneratedDocumentBySlugifiedNameV2(input: $input) { error errorMessage data { id data { pobCode } } } } } }";
const EXPORT: &str = "query Poe2UgDocumentWidgetBuildPlannerExportQuery($input: Poe2UserGeneratedDocumentInputById!, $variantId: String!) { poe2 { documents { userGeneratedDocumentById(input: $input) { error errorMessage data { exportToGame(variantId: $variantId) } } } } }";
const MAX_VARIANTS: usize = 40;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub id: String,
    /// The `name` inside the file, which the site composes as "<stage> - <guide title>".
    pub name: String,
    /// The Build Planner file as the site produced it, with `link` filled in.
    pub json: String,
    pub passives: usize,
    pub skills: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub slug: String,
    pub url: String,
    /// A pobb.in link or a raw build code, when the author attached one.
    pub pob_code: Option<String>,
    pub variants: Vec<Variant>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub game: Game,
    /// Set for a build on its author's profile, which the site's own build list does not know.
    pub author: Option<String>,
    pub slug: String,
}

impl Link {
    fn path(&self) -> String {
        let profile = self.author.as_ref().map(|a| format!("profile/{a}/")).unwrap_or_default();
        format!("{}/{profile}builds/{}", section(self.game), self.slug)
    }
}

/// Reads `mobalytics.gg/<poe-2 or poe>/builds/<slug>` and `/<poe-2 or poe>/profile/<author>/builds/<slug>`.
pub fn build_link(url: &str) -> Option<Link> {
    let rest = url.trim();
    let rest = rest.strip_prefix("https://").or_else(|| rest.strip_prefix("http://"))?;
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let path = rest.strip_prefix("mobalytics.gg/")?;
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/');
    let game = match parts.next()? {
        "poe-2" => Game::Poe2,
        "poe" => Game::Poe1,
        _ => return None,
    };
    let mut kind = parts.next()?;
    let mut author = None;
    if kind == "profile" {
        author = Some(parts.next().filter(|a| !a.is_empty())?.to_string());
        kind = parts.next()?;
    }
    let slug = parts.next().filter(|s| kind == "builds" && !s.is_empty())?.to_string();
    Some(Link { game, author, slug })
}

fn section(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "poe",
        Game::Poe2 => "poe-2",
    }
}

#[derive(Deserialize)]
struct Envelope {
    data: Option<Value>,
    errors: Option<Vec<Value>>,
}

async fn query(link: &Link, op: &str, query: &str, variables: Value) -> Result<Value, String> {
    let section = section(link.game);
    let headers = [("accept", "application/json".to_string()), ("origin", "https://mobalytics.gg".to_string()),
        ("referer", format!("https://mobalytics.gg/{}", link.path()))];
    let text = crate::source_net::post_json(&format!("https://mobalytics.gg/api/{section}/v1/graphql/query"),
        json!({ "operationName": op, "variables": variables, "query": query }), &headers, 2 << 20).await
        .map_err(|e| crate::source_net::site_message("Mobalytics", e))?;
    let env: Envelope = serde_json::from_str(&text).map_err(|_| "Mobalytics returned something other than JSON".to_string())?;
    if let Some(errs) = env.errors.filter(|e| !e.is_empty()) {
        let msg = errs[0].get("message").and_then(Value::as_str).unwrap_or("unknown error");
        return Err(format!("Mobalytics: {msg}"));
    }
    env.data.ok_or_else(|| "Mobalytics returned no data".to_string())
}

fn doc_error(node: &Value) -> Option<String> {
    let err = node.get("error").and_then(Value::as_str)?;
    let msg = node.get("errorMessage").and_then(Value::as_str).unwrap_or("");
    Some(if msg.is_empty() { err.to_string() } else { format!("{err}: {msg}") })
}

/// Resolve a build page to its PoB code and one Build Planner file per variant.
pub async fn resolve(url: &str) -> Result<Resolved, String> {
    resolve_inner(url, None, false).await
}

pub(crate) async fn inspect(url: &str, variant: Option<&str>) -> Result<Resolved, String> {
    resolve_inner(url, variant, true).await
}

async fn resolve_inner(url: &str, selected: Option<&str>, inspect: bool) -> Result<Resolved, String> {
    let link = build_link(url).ok_or_else(|| "Not a Mobalytics build link (expected mobalytics.gg/poe-2/builds/<name> or mobalytics.gg/poe-2/profile/<author>/builds/<name>, or the same under /poe/)".to_string())?;
    let (game, slug) = (link.game, link.slug.clone());
    let page = format!("https://mobalytics.gg/{}", link.path());
    let root = match game {
        Game::Poe1 => "poe",
        Game::Poe2 => "poe2",
    };
    let (data, field) = match &link.author {
        Some(author) => {
            let by_author = if game == Game::Poe1 { BY_AUTHOR_POE1 } else { BY_AUTHOR };
            let input = json!({ "authorProfileName": crate::percent_decode(author), "slugifiedName": slug, "type": "builds" });
            (query(&link, "PobReduxDocumentByAuthor", by_author, json!({ "input": input })).await?, "userGeneratedDocumentBySlugifiedNameV2")
        }
        None => {
            let by_slug = if game == Game::Poe1 { BY_SLUG_POE1 } else { BY_SLUG };
            (query(&link, "PobReduxDocumentBySlug", by_slug, json!({ "input": { "slug": slug, "type": "builds" } })).await?, "userGeneratedDocumentBySlug")
        }
    };
    let doc = &data[root]["documents"][field];
    if let Some(e) = doc_error(doc) {
        return Err(if e.starts_with("NOT_FOUND") { format!("Mobalytics has no build at {page}") } else { format!("Mobalytics: {e}") });
    }
    let id = doc["data"]["id"].as_str().ok_or_else(|| "Mobalytics: the build has no id".to_string())?.to_string();
    let pob_code = doc["data"]["data"]["pobCode"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if game == Game::Poe1 {
        let pob_code = pob_code.ok_or_else(|| format!("The Mobalytics build at {page} has no Path of Building code"))?;
        return Ok(Resolved { slug, url: page, pob_code: Some(pob_code), variants: Vec::new() });
    }
    let variant_ids = variant_ids(&doc["data"]["data"]["buildVariants"]["values"]);

    let mut variants = Vec::with_capacity(variant_ids.len());
    if let Some(selected) = selected {
        if !variant_ids.iter().any(|id| id == selected) { return Err("source_unknown_variant".into()); }
    }
    for (index, vid) in variant_ids.into_iter().enumerate() {
        if inspect && selected != Some(vid.as_str()) {
            variants.push(Variant { id: vid, name: format!("Variant {}", index + 1), json: String::new(), passives: 0, skills: 0 });
            continue;
        }
        let data = query(&link, "Poe2UgDocumentWidgetBuildPlannerExportQuery", EXPORT, json!({ "input": { "id": id }, "variantId": vid })).await?;
        let node = &data["poe2"]["documents"]["userGeneratedDocumentById"];
        if let Some(e) = doc_error(node) {
            log::warn!("mobalytics: variant {vid} of {slug}: {e}");
            continue;
        }
        let Some(raw) = node["data"]["exportToGame"].as_str() else { continue };
        let Ok(mut file) = serde_json::from_str::<Value>(raw) else { continue };
        let Some(obj) = file.as_object_mut() else { continue };
        obj.entry("link").or_insert_with(|| Value::String(page.clone()));
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("Build").trim().to_string();
        let count = |k: &str| obj.get(k).and_then(Value::as_array).map_or(0, Vec::len);
        variants.push(Variant { id: vid, name, passives: count("passives"), skills: count("skills"), json: file.to_string() });
    }
    if variants.is_empty() && pob_code.is_none() {
        return Err(format!("Mobalytics returned neither a build code nor any Build Planner files for {page}"));
    }
    Ok(Resolved { slug, url: page, pob_code, variants })
}

fn variant_ids(values: &Value) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for value in values.as_array().into_iter().flatten() {
        let Some(id) = value["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 128) else { continue };
        if !ids.iter().any(|existing| existing == id) { ids.push(id.to_string()); }
        if ids.len() == MAX_VARIANTS { break; }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::{build_link, variant_ids, Link, MAX_VARIANTS};
    use crate::game::Game;

    #[test]
    fn variants_truncate_instead_of_failing() {
        let values: Vec<_> = (0..MAX_VARIANTS + 5).map(|i| serde_json::json!({ "id": format!("v{i}") })).collect();
        let ids = variant_ids(&serde_json::json!(values));
        assert_eq!(ids.len(), MAX_VARIANTS);
        assert_eq!(ids[0], "v0");
        assert_eq!(variant_ids(&serde_json::json!([{ "id": "a" }, { "id": "a" }, { "id": "" }])), ["a"]);
    }

    #[test]
    fn source_errors_keep_import_wording() {
        assert_eq!(crate::source_net::site_message("Mobalytics", "source_http:404".into()), "Mobalytics returned HTTP 404 Not Found");
    }

    #[test]
    fn links() {
        let build_slug = |url: &str| build_link(url).filter(|l| l.author.is_none()).map(|l| (l.game, l.slug));
        for (section, game) in [("poe-2", Game::Poe2), ("poe", Game::Poe1)] {
            let url = format!("https://mobalytics.gg/{section}/profile/someone/builds/1-0-maces");
            let link = Link { game, author: Some("someone".into()), slug: "1-0-maces".into() };
            assert_eq!(build_link(&format!("{url}/?ref=1#top")), Some(link.clone()));
            assert_eq!(format!("https://mobalytics.gg/{}", link.path()), url);
        }
        for path in ["poe-2/profile/someone", "poe-2/profile/someone/builds/", "poe-2/profile//builds/x", "poe-2/profile/someone/guides/x", "lol/builds/x"] {
            assert_eq!(build_link(&format!("https://mobalytics.gg/{path}")), None, "{path}");
        }
        assert_eq!(build_slug("https://mobalytics.gg/poe-2/builds/twister-gemling-legionnaire"), Some((Game::Poe2, "twister-gemling-legionnaire".into())));
        assert_eq!(build_slug("http://www.mobalytics.gg/poe-2/builds/x/?ref=1"), Some((Game::Poe2, "x".into())));
        assert_eq!(build_slug("https://mobalytics.gg/poe-2/builds/"), None);
        assert_eq!(build_slug("https://mobalytics.gg/poe/builds/fubgun-winter-orb-elementalist"), Some((Game::Poe1, "fubgun-winter-orb-elementalist".into())));
        assert_eq!(build_slug("https://mobalytics.gg/poe/builds/"), None);
        assert_eq!(build_slug("https://mobalytics.gg/poe/guides/abc"), None);
        assert_eq!(build_slug("https://pobb.in/abc"), None);
    }
}
