use crate::{config::AppConfig, image_utils, local_db};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
  collections::{hash_map::DefaultHasher, HashMap, HashSet},
  hash::{Hash, Hasher},
  path::{Path, PathBuf},
  sync::{Arc, OnceLock},
  time::Duration,
};

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct SearchOpts {
  pub source: String, pub img_type: String, pub aspect: String,
  pub license_free: bool, pub limit: usize
}
#[derive(Serialize, Clone)]
pub struct SearchItem { pub url: String, pub thumb: String, pub title: String, pub source: String, pub width: u32, pub height: u32, pub tags: Vec<String> }
#[derive(Serialize, Clone)]
pub struct SearchResult { pub query: String, pub items: Vec<SearchItem>, pub message: String }

fn client() -> reqwest::Client {
  // Reuse a single connection pool for search and preview downloads. Creating a fresh
  // client for every thumbnail caused needless TLS handshakes and made large result
  // grids particularly unreliable on slower connections.
  static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
  CLIENT.get_or_init(|| {
    reqwest::Client::builder()
      .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
      .connect_timeout(Duration::from_secs(5))
      .timeout(Duration::from_secs(16))
      .pool_idle_timeout(Duration::from_secs(45))
      .pool_max_idle_per_host(8)
      .redirect(reqwest::redirect::Policy::limited(10))
      .build()
      .unwrap_or_else(|_| reqwest::Client::new())
  }).clone()
}
fn match_aspect(w: u32, h: u32, aspect: &str) -> bool {
  if w == 0 || h == 0 || aspect.is_empty() || aspect == "all" { return true; }
  let r = w as f32 / h as f32;
  match aspect { "wide" => r > 1.15, "tall" => r < 0.87, "square" => (r - 1.0).abs() <= 0.18, _ => true }
}
fn q_with_type(q: &str, t: &str) -> String {
  match t { "bw" => format!("{} black and white vintage", q), "clipart" => format!("{} vector illustration", q), "photo" => format!("{} photo", q), _ => q.to_string() }
}

fn is_supported_raster_mime(mime: &str) -> bool {
  matches!(mime.trim().to_ascii_lowercase().as_str(),
    "image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "image/gif" |
    "image/bmp" | "image/x-ms-bmp" | "image/tiff" | "image/x-tiff")
}

fn has_unsupported_document_extension(candidate: &str) -> bool {
  let path = url::Url::parse(candidate).ok().map(|value| value.path().to_ascii_lowercase())
    .unwrap_or_else(|| candidate.to_ascii_lowercase());
  [".svg", ".svgz", ".djvu", ".pdf", ".ico", ".html", ".htm"]
    .iter().any(|extension| path.ends_with(extension))
}

fn is_irrelevant_brand_asset(item: &SearchItem, query: &str) -> bool {
  let terms = query.to_ascii_lowercase();
  let user_requested_brand_asset = terms.split(|ch: char| !ch.is_alphanumeric())
    .any(|term| matches!(term, "logo" | "logos" | "icon" | "icons" | "favicon"));
  if user_requested_brand_asset { return false; }

  // Search results from local indexes and image providers may expose the real
  // filename only in the URL (for example app_icon.png or logo-small.jpg).
  let metadata = format!("{} {} {} {}", item.title, item.tags.join(" "), item.url, item.thumb).to_ascii_lowercase();
  let normalized = metadata.replace('_', " ").replace('-', " ").replace('.', " ").replace('/', " ").replace('\\', " ");
  ["favicon", "website logo", "site logo", "brand logo", "company logo", "app icon", "application icon", "app logo", "browser icon", "navigation icon", "bytebeat flux"]
    .iter().any(|marker| normalized.contains(marker))
    || normalized.split_whitespace().any(|word| word == "logo")
}

fn keep_search_item(item: &SearchItem, query: &str) -> bool {
  !has_unsupported_document_extension(&item.url)
    && !has_unsupported_document_extension(&item.thumb)
    // Wikimedia sometimes points its image URL at a raster preview while the
    // actual file title is a DjVu/PDF document. Inspect the displayed title too.
    && !has_unsupported_document_extension(&item.title)
    && !is_irrelevant_brand_asset(item, query)
}
fn is_commercial_editable_license(short_name: &str, usage_terms: &str) -> bool {
  let value = format!("{short_name} {usage_terms}").to_ascii_lowercase();
  let compact = value.replace(' ', "").replace('_', "-");
  if compact.contains("by-nc") || compact.contains("by/ nc") || compact.contains("noncommercial")
    || compact.contains("non-commercial") || compact.contains("by-nd")
    || compact.contains("no derivatives") || compact.contains("no-derivatives") {
    return false;
  }
  compact.contains("cc0") || compact.contains("publicdomain") || value.contains("public domain")
    || compact.contains("ccby") || value.contains("cc by") || compact.contains("cc-by") || value.contains("creative commons attribution")
}

async fn search_wikimedia(cl: &reqwest::Client, q: &str, opts: &SearchOpts) -> Vec<SearchItem> {
  let mut out = Vec::new();
  let wiki_limit = opts.limit.clamp(1, 20);
  let u = format!("https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch={}&gsrlimit={}&prop=imageinfo|categories&iiprop=url|mime|size|extmetadata&iiurlwidth=540&cllimit=max&clshow=!hidden&format=json", urlencoding::encode(&q_with_type(q, &opts.img_type)), wiki_limit);
  let Ok(v) = cl.get(&u).timeout(Duration::from_secs(7)).header("User-Agent","BytebeatFluxStudio/0.7.8").send().await else { return out; };
  if !v.status().is_success() { return out; }
  let Ok(j) = v.json::<serde_json::Value>().await else { return out; };
  if let Some(pages) = j.pointer("/query/pages").and_then(|x| x.as_object()) {
    for (_, p) in pages { if let Some(ii) = p.pointer("/imageinfo/0") {
      let mime = ii.get("mime").and_then(|m| m.as_str()).unwrap_or("");
      if !is_supported_raster_mime(mime) { continue; }
      let license_name = ii.pointer("/extmetadata/LicenseShortName/value")
        .and_then(|value| value.as_str()).unwrap_or("").trim().to_string();
      let usage_terms = ii.pointer("/extmetadata/UsageTerms/value")
        .and_then(|value| value.as_str()).unwrap_or("").trim().to_string();
      if opts.license_free && !is_commercial_editable_license(&license_name, &usage_terms) {
        continue;
      }
      let w = ii.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      let h = ii.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      if !match_aspect(w, h, &opts.aspect) { continue; }
      let full = ii.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
      let th = ii.get("thumburl").and_then(|x| x.as_str()).unwrap_or(&full).to_string();
      let title = p.get("title").and_then(|x| x.as_str()).unwrap_or("Wikimedia").replace("File:","");
      let tags = p.get("categories").and_then(|value| value.as_array()).map(|values| {
        values.iter().filter_map(|category| category.get("title").and_then(|name| name.as_str()).map(|name| name.trim_start_matches("Category:").to_string())).take(40).collect::<Vec<_>>()
      }).unwrap_or_default();
      if !full.is_empty() { out.push(SearchItem { url: full, thumb: th, title, source: if opts.license_free && !license_name.is_empty() { format!("Wikimedia · {license_name}") } else { "Wikimedia".into() }, width: w, height: h, tags }); }
    }}
  }
  out
}
async fn search_openverse(cl: &reqwest::Client, q: &str, opts: &SearchOpts) -> Vec<SearchItem> {
  let mut out = Vec::new();
  // Openverse is the primary low-overhead image index: one public API request,
  // relevance-ranked results, and tag metadata used below to reject mismatches.
  let page_size = opts.limit.clamp(1, 20);
  let mut u = format!("https://api.openverse.org/v1/images/?q={}&page_size={}&mature=false", urlencoding::encode(q), page_size);
  if matches!(opts.aspect.as_str(), "wide" | "tall" | "square") { u.push_str(&format!("&aspect_ratio={}", opts.aspect)); }
  if opts.img_type == "photo" { u.push_str("&category=photograph"); }
  else if opts.img_type == "art" { u.push_str("&category=illustration,digitized_artwork"); }
  if opts.license_free { u.push_str("&license_type=commercial,modification"); }
  let Ok(r) = cl.get(&u).timeout(Duration::from_secs(7)).header("User-Agent","BytebeatFluxStudio/0.7.8").send().await else { return out; };
  if !r.status().is_success() { return out; }
  let Ok(j) = r.json::<serde_json::Value>().await else { return out; };
  if let Some(arr) = j.get("results").and_then(|x| x.as_array()) {
    for it in arr {
      let mime = it.get("mimetype").and_then(|value| value.as_str()).unwrap_or("");
      if !mime.is_empty() && !is_supported_raster_mime(mime) { continue; }
      let full = it.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string();
      let th = it.get("thumbnail").and_then(|x| x.as_str()).unwrap_or(&full).to_string();
      let title = it.get("title").and_then(|x| x.as_str()).unwrap_or("Openverse").to_string();
      let tags = it.get("tags").and_then(|value| value.as_array()).map(|values| {
        values.iter().filter_map(|tag| tag.get("name").and_then(|name| name.as_str()).map(str::to_string)).take(40).collect::<Vec<_>>()
      }).unwrap_or_default();
      let w = it.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      let h = it.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      if full.starts_with("http") && match_aspect(w, h, &opts.aspect) { out.push(SearchItem { url: full, thumb: th, title, source: "Openverse".into(), width: w, height: h, tags }); }
    }
  }
  out
}
#[derive(Deserialize)]
struct DdgImg {
  image: Option<String>,
  thumbnail: Option<String>,
  title: Option<String>,
  width: Option<u32>,
  height: Option<u32>,
}

#[derive(Deserialize, Default)]
struct DdgResp {
  #[serde(default)]
  results: Vec<DdgImg>,
}
fn extract_vqd_token(html: &str) -> Option<String> {
  static VQD_PATTERN: OnceLock<Regex> = OnceLock::new();
  let pattern = VQD_PATTERN.get_or_init(|| {
    Regex::new(r#"(?i)["']?vqd["']?\s*[:=]\s*["']?([^"'&\s<>]+)"#)
      .expect("valid DuckDuckGo token pattern")
  });
  pattern
    .captures(html)
    .and_then(|captures| captures.get(1))
    .map(|value| value.as_str().to_string())
    .filter(|value| !value.is_empty())
}

async fn search_ddg(cl: &reqwest::Client, q: &str, safe: bool, opts: &SearchOpts) -> Vec<SearchItem> {
  let mut out = Vec::new();
  // DuckDuckGo's scraped image results do not expose a reliable per-image
  // license record. Do not present them as commercially editable when the
  // user explicitly enabled that restriction.
  if opts.license_free { return out; }
  let qq = if opts.img_type == "bw" { format!("{} black and white", q) } else { q.to_string() };
  let landing_url = format!(
    "https://duckduckgo.com/?q={}&ia=images&iax=images",
    urlencoding::encode(&qq)
  );
  let Ok(response) = cl
    .get(&landing_url)
    .timeout(Duration::from_secs(5))
    .header("Accept", "text/html,application/xhtml+xml")
    .header("Accept-Language", "de-DE,de;q=0.9,en;q=0.7")
    .send()
    .await
  else {
    return out;
  };
  if !response.status().is_success() {
    return out;
  }
  let Ok(html) = response.text().await else { return out; };
  let Some(vqd) = extract_vqd_token(&html) else { return out; };

  let image_type = match opts.img_type.as_str() {
    "photo" => "type:photo",
    "clipart" => "type:clipart",
    "transparent" => "type:transparent",
    _ => "",
  };
  let layout = match opts.aspect.as_str() {
    "wide" => "layout:Wide",
    "tall" => "layout:Tall",
    "square" => "layout:Square",
    _ => "",
  };
  let license = if opts.license_free { "license:Share" } else { "" };
  let filters = format!(",{image_type},,{layout},{license}");
  let image_url = format!(
    "https://duckduckgo.com/i.js?l=wt-wt&o=json&q={}&vqd={}&f={}&p={}",
    urlencoding::encode(&qq),
    urlencoding::encode(&vqd),
    urlencoding::encode(&filters),
    if safe { "1" } else { "-1" }
  );
  let Ok(response) = cl
    .get(&image_url)
    .timeout(Duration::from_secs(5))
    .header("Referer", &landing_url)
    .header("Accept", "application/json,text/javascript,*/*")
    .send()
    .await
  else {
    return out;
  };
  if !response.status().is_success() {
    return out;
  }
  let Ok(data) = response.json::<DdgResp>().await else { return out; };
  for item in data.results.into_iter().take(opts.limit.clamp(1, 20)) {
    let Some(full) = item.image.filter(|url| url.starts_with("https://") || url.starts_with("http://")) else {
      continue;
    };
    let width = item.width.unwrap_or(0);
    let height = item.height.unwrap_or(0);
    if !match_aspect(width, height, &opts.aspect) {
      continue;
    }
    let thumbnail = item.thumbnail.filter(|url| url.starts_with("https://") || url.starts_with("http://"))
      .unwrap_or_else(|| full.clone());
    out.push(SearchItem {
      url: full,
      thumb: thumbnail,
      title: item.title.unwrap_or_else(|| "Web".into()),
      source: "Websuche".into(),
      width,
      height,
      tags: Vec::new(),
    });
  }
  out
}
async fn search_pexels(cl: &reqwest::Client, key: &str, q: &str, opts: &SearchOpts) -> Vec<SearchItem> {
  let mut out = Vec::new(); if key.trim().is_empty() { return out; }
  let ori = match opts.aspect.as_str() { "wide" => "&orientation=landscape", "tall" => "&orientation=portrait", "square" => "&orientation=square", _ => "" };
  let u = format!("https://api.pexels.com/v1/search?query={}&per_page=18{}", urlencoding::encode(q), ori);
  let Ok(r) = cl.get(&u).timeout(Duration::from_secs(6)).header("Authorization", key.trim()).send().await else { return out; };
  if !r.status().is_success() { return out; }
  let Ok(j) = r.json::<serde_json::Value>().await else { return out; };
  if let Some(arr) = j.get("photos").and_then(|x| x.as_array()) {
    for it in arr {
      let full = it.pointer("/src/large2x").or_else(|| it.pointer("/src/original")).and_then(|x| x.as_str()).unwrap_or("").to_string();
      let th = it.pointer("/src/medium").and_then(|x| x.as_str()).unwrap_or(&full).to_string();
      let title = it.get("alt").and_then(|x| x.as_str()).unwrap_or("Pexels").to_string();
      let w = it.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      let h = it.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      if full.starts_with("http") { out.push(SearchItem { url: full, thumb: th, title, source: "Pexels".into(), width: w, height: h, tags: Vec::new() }); }
    }
  }
  out
}
async fn search_brave(cl: &reqwest::Client, key: &str, q: &str, safe: bool, opts: &SearchOpts) -> Vec<SearchItem> {
  let mut out = Vec::new(); if key.trim().is_empty() || opts.license_free { return out; }
  let u = format!("https://api.search.brave.com/res/v1/images/search?q={}&count=20&safesearch={}", urlencoding::encode(&q_with_type(q, &opts.img_type)), if safe { "strict" } else { "off" });
  let Ok(r) = cl.get(&u).timeout(Duration::from_secs(6)).header("X-Subscription-Token", key.trim()).send().await else { return out; };
  if !r.status().is_success() { return out; }
  let Ok(j) = r.json::<serde_json::Value>().await else { return out; };
  if let Some(arr) = j.get("results").and_then(|x| x.as_array()) {
    for it in arr {
      let full = it.pointer("/properties/url").and_then(|x| x.as_str()).unwrap_or("").to_string();
      let th = it.pointer("/thumbnail/src").and_then(|x| x.as_str()).unwrap_or(&full).to_string();
      let title = it.get("title").and_then(|x| x.as_str()).unwrap_or("Brave").to_string();
      let w = it.pointer("/properties/width").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      let h = it.pointer("/properties/height").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
      if full.starts_with("http") && match_aspect(w, h, &opts.aspect) { out.push(SearchItem { url: full, thumb: th, title, source: "Brave".into(), width: w, height: h, tags: Vec::new() }); }
    }
  }
  out
}
fn is_disallowed_custom_host(host: &str) -> bool {
  let lower = host.to_ascii_lowercase();
  let is_loopback_ip = host.parse::<std::net::IpAddr>()
    .map(|address| address.is_loopback() || address.is_unspecified())
    .unwrap_or(false);
  lower == "localhost" || lower.ends_with(".localhost") || is_loopback_ip || lower.contains(".onion")
}

async fn search_custom_site(cl: &reqwest::Client, site: &str, q: &str, safe: bool, opts: &SearchOpts) -> Vec<SearchItem> {
  // A custom source is a domain restriction, not a request to scrape its homepage.
  // Scraping img[src] from a landing page previously returned logos, banners and
  // unrelated navigation graphics as if they were search matches.
  let candidate = if site.contains("://") { site.to_string() } else { format!("https://{site}") };
  let Ok(parsed) = url::Url::parse(&candidate) else { return Vec::new(); };
  let Some(host) = parsed.host_str() else { return Vec::new(); };
  if !matches!(parsed.scheme(), "http" | "https") || is_disallowed_custom_host(host) {
    return Vec::new();
  }
  search_ddg(cl, &format!("site:{host} {q}"), safe, opts).await
}

fn search_query_variants(query: &str) -> Vec<String> {
  let trimmed = query.trim();
  if trimmed.is_empty() { return Vec::new(); }

  // Accept both compact German age notation ("Frau 20j") and natural
  // language forms ("Frau 20 Jahre", "20 Jahre Frau") as well as English.
  let pattern = Regex::new(
    r"(?i)\b(?:frau|woman)\s+(\d{1,2})\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)?\b|\b(\d{1,2})\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)\s+(?:frau|woman)\b"
  ).expect("valid age phrase regex");
  let mut variants = Vec::new();
  if let Some(captures) = pattern.captures(trimmed) {
    if let Some(age) = captures.get(1).or_else(|| captures.get(2)).map(|value| value.as_str()) {
      let remainder = pattern.replace(trimmed, " ").to_string();
      let remainder = remainder.split_whitespace().collect::<Vec<_>>().join(" ");
      let remainder_en = remainder.replace("blond", "blonde").replace("Blond", "Blonde");
      let english = format!("{age} year old woman {remainder_en}").trim().to_string();
      // Do not invent "portrait" as a mandatory term. A user asking for a
      // blonde woman may want a full-body photo, candid shot or landscape scene.
      let broad_subject = format!("woman {}", remainder_en).trim().to_string();
      let portrait_variant = format!("woman {} portrait", remainder_en).trim().to_string();
      for variant in [broad_subject, portrait_variant, english] {
        if !variant.is_empty() && !variants.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&variant)) {
          variants.push(variant);
        }
      }
    }
  }
  if !variants.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed)) {
    variants.push(trimmed.to_string());
  }
  variants
}

fn requested_age(query: &str) -> Option<u32> {
  static PATTERN: OnceLock<Regex> = OnceLock::new();
  let pattern = PATTERN.get_or_init(|| Regex::new(
    r"(?i)\b(?:frau|woman)\s+(\d{1,2})\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)?\b|\b(\d{1,2})\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)\s+(?:frau|woman)\b"
  ).expect("valid requested-age regex"));
  pattern.captures(query).and_then(|captures| {
    captures.get(1).or_else(|| captures.get(2)).and_then(|value| value.as_str().parse::<u32>().ok())
  }).filter(|age| (18..=99).contains(age))
}

fn explicit_ages(metadata: &str) -> Vec<u32> {
  static PATTERN: OnceLock<Regex> = OnceLock::new();
  let pattern = PATTERN.get_or_init(|| Regex::new(r"(?i)\b(\d{1,2})[\s-]*(?:jahre|jahren|years?[\s-]+old|yo|j)\b|\baged\s+(\d{1,2})\b")
    .expect("valid explicit-age regex"));
  pattern.captures_iter(metadata).filter_map(|captures| {
    captures.get(1).or_else(|| captures.get(2)).and_then(|value| value.as_str().parse::<u32>().ok())
  }).filter(|age| (18..=99).contains(age)).collect()
}

fn normalized_words(value: &str) -> Vec<String> {
  let normalized = value.to_lowercase()
    .replace('ä', "ae").replace('ö', "oe").replace('ü', "ue").replace('ß', "ss");
  normalized.split(|ch: char| !ch.is_alphanumeric())
    .filter(|word| word.len() > 1 && !(word.len() <= 2 && word.chars().all(|ch| ch.is_ascii_digit())))
    .map(str::to_string).collect()
}

fn query_keywords(query: &str) -> Vec<String> {
  const STOP: &[&str] = &[
    "ein", "eine", "einer", "eines", "der", "die", "das", "den", "dem", "des", "und", "oder", "mit", "ohne", "im", "in", "am", "an", "auf", "bei", "fuer", "von", "vom", "zu", "zum", "zur", "the", "a", "an", "and", "or", "with", "without", "of", "in", "on", "at", "for", "from", "to", "image", "images", "picture", "pictures", "photo", "photos", "bild", "bilder", "foto", "fotos"
  ];
  static AGE_PATTERN: OnceLock<Regex> = OnceLock::new();
  let age_pattern = AGE_PATTERN.get_or_init(|| Regex::new(
    r"(?i)\b(?:frau|woman)\s+\d{1,2}\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)?\b|\b\d{1,2}\s*(?:(?:j(?:ahre|ahren?)?)|years?\s+old)\s+(?:frau|woman)\b",
  ).expect("valid age keyword regex"));
  let normalized = age_pattern.replace_all(query, "frau");
  let mut result = Vec::new();
  for word in normalized_words(&normalized) {
    if STOP.contains(&word.as_str()) || matches!(word.as_str(), "j" | "jahre" | "jahren" | "year" | "years" | "old") { continue; }
    if !result.iter().any(|existing: &String| existing == &word) { result.push(word); }
  }
  result
}

fn keyword_aliases(word: &str) -> Vec<String> {
  let mut aliases = vec![word.to_string()];
  let extra: &[&str] = match word {
    "frau" | "frauen" | "woman" | "women" => &["frau", "woman", "women", "female"],
    "mann" | "maenner" | "man" | "men" => &["mann", "man", "men", "male"],
    "auto" | "autos" | "automobil" | "pkw" => &["auto", "car", "automobile", "vehicle"],
    "hund" | "hunde" => &["hund", "dog", "dogs"],
    "katze" | "katzen" => &["katze", "cat", "cats"],
    "pferd" | "pferde" => &["pferd", "horse", "horses"],
    "sonnenuntergang" => &["sonnenuntergang", "sunset"],
    "wald" | "waelder" => &["wald", "forest", "woodland"],
    "blume" | "blumen" => &["blume", "flower", "flowers"],
    "meer" | "ozean" => &["meer", "sea", "ocean"],
    "berg" | "berge" | "gebirge" => &["berg", "mountain", "mountains", "range"],
    "bruecke" => &["bruecke", "bridge"],
    "gebaeude" | "haus" | "haeuser" => &["gebaeude", "building", "house", "architecture"],
    "schnee" => &["schnee", "snow", "snowfall"],
    "regen" => &["regen", "rain", "rainy"],
    "sonne" => &["sonne", "sun", "sunlight"],
    "himmel" => &["himmel", "sky"],
    "wolke" | "wolken" => &["wolke", "wolken", "cloud", "clouds"],
    "blau" => &["blau", "blue"],
    "rot" => &["rot", "red"],
    "gruen" => &["gruen", "green"],
    "gelb" => &["gelb", "yellow"],
    "schwarz" => &["schwarz", "black"],
    "weiss" => &["weiss", "white"],
    "nacht" => &["nacht", "night"],
    "abend" => &["abend", "evening"],
    "morgen" => &["morgen", "morning"],
    "stadt" => &["stadt", "city", "urban"],
    "dorf" => &["dorf", "village"],
    "landschaft" => &["landschaft", "landscape", "scenery"],
    "see" => &["see", "lake"],
    "strand" => &["strand", "beach"],
    "zug" => &["zug", "train", "railway"],
    "flugzeug" => &["flugzeug", "airplane", "aircraft"],
    "schiff" | "boot" => &["schiff", "boot", "ship", "boat"],
    "motorrad" => &["motorrad", "motorcycle", "motorbike"],
    "fahrrad" => &["fahrrad", "bicycle", "bike"],
    "lastwagen" | "lkw" => &["lastwagen", "lkw", "truck"],
    "traktor" => &["traktor", "tractor"],
    "wartburg" => &["wartburg", "car", "automobile"],
    "trabant" => &["trabant", "car", "automobile"],
    "polonez" => &["polonez", "car", "automobile"],
    "skoda" | "škoda" => &["skoda", "škoda", "car", "automobile"],
    "lada" => &["lada", "car", "automobile"],
    "fiat" => &["fiat", "car", "automobile"],
    "uaz" => &["uaz", "jeep", "vehicle"],
    "oldtimer" => &["oldtimer", "classic", "car", "vintage"],
    "blond" | "blonde" => &["blond", "blonde"],
    "strasse" => &["strasse", "street", "road"],
    _ => &[],
  };
  for alias in extra {
    if !aliases.iter().any(|existing| existing.as_str() == *alias) { aliases.push((*alias).to_string()); }
  }
  aliases
}

fn is_core_subject_keyword(word: &str) -> bool {
  matches!(word,
    "frau" | "frauen" | "woman" | "women" | "female" |
    "mann" | "maenner" | "man" | "men" | "male" |
    "hund" | "hunde" | "dog" | "dogs" | "katze" | "katzen" | "cat" | "cats" |
    "pferd" | "pferde" | "horse" | "horses" | "vogel" | "voegel" | "bird" | "birds" |
    "auto" | "autos" | "car" | "cars" | "automobil" | "automobile" | "pkw" | "vehicle" | "vehicles" |
    "wartburg" | "trabant" | "polonez" | "skoda" | "lada" | "fiat" | "uaz" |
    "haus" | "haeuser" | "house" | "building" | "gebaeude" | "architecture" |
    "baum" | "baeume" | "tree" | "trees" | "blume" | "blumen" | "flower" | "flowers" |
    "wald" | "forest" | "meer" | "sea" | "ocean" | "berg" | "berge" | "mountain" | "mountains" |
    "bruecke" | "bridge" | "zug" | "train" | "flugzeug" | "airplane" | "aircraft" |
    "schiff" | "ship" | "boot" | "boat" | "motorrad" | "motorcycle" | "fahrrad" | "bicycle"
  )
}

fn is_usable_search_item(item: &SearchItem, query: &str) -> bool {
  keep_search_item(item, query) && item_relevance(item, query) > 0
}

fn usable_web_result_count(items: &[SearchItem], query: &str) -> usize {
  items.iter()
    .filter(|item| !item.source.starts_with("Lokal-Archiv") && !item.source.starts_with("dHash"))
    .filter(|item| is_usable_search_item(item, query))
    .count()
}

fn item_relevance(item: &SearchItem, query: &str) -> i32 {
  // Local keyword/visual-index results have already passed the local catalog's
  // token matching or perceptual-distance ranking.
  if item.source.starts_with("Lokal-Archiv") || item.source.starts_with("dHash") {
    return 100;
  }

  // A result explicitly describing a different age must not pass a requested-age
  // search just because it contains the generic word "woman" or "Frau".
  if let Some(age) = requested_age(query) {
    let age_metadata = format!("{} {}", item.title, item.tags.join(" "));
    let declared_ages = explicit_ages(&age_metadata);
    if !declared_ages.is_empty() && !declared_ages.contains(&age) {
      return 0;
    }
  }

  let keywords = query_keywords(query);
  if keywords.is_empty() {
    return 1;
  }

  let title_words = normalized_words(&item.title);
  let tag_words = normalized_words(&item.tags.join(" "));
  let url_path = url::Url::parse(&item.url)
    .ok()
    .map(|value| value.path().to_string())
    .unwrap_or_else(|| item.url.clone());
  let url_words = normalized_words(
    &url_path
      .replace('-', " ")
      .replace('_', " ")
      .replace('.', " ")
      .replace('/', " "),
  );

  let mut score = 0_i32;
  let mut semantic_matches = 0_usize;
  let numeric_keywords = keywords
    .iter()
    .filter(|keyword| keyword.chars().all(|character| character.is_ascii_digit()))
    .collect::<Vec<_>>();
  let semantic_keywords = keywords
    .iter()
    .filter(|keyword| !keyword.chars().all(|character| character.is_ascii_digit()))
    .collect::<Vec<_>>();

  // Numbers in a model name (e.g. "Wartburg 353" or "Trabant 601") are
  // identifiers and remain mandatory. Age numbers are removed earlier by
  // query_keywords because public image catalogs rarely tag a person's age.
  for keyword in numeric_keywords {
    let found = [title_words.as_slice(), tag_words.as_slice(), url_words.as_slice()]
      .iter()
      .any(|words| words.iter().any(|word| word == keyword));
    if !found {
      return 0;
    }
    score += 12;
  }

  for keyword in semantic_keywords.iter() {
    let aliases = keyword_aliases(keyword);
    let title_hit = aliases.iter().any(|alias| title_words.iter().any(|word| word == alias));
    let tag_hit = aliases.iter().any(|alias| tag_words.iter().any(|word| word == alias));
    let url_hit = aliases.iter().any(|alias| url_words.iter().any(|word| word == alias));
    if title_hit || tag_hit || url_hit {
      semantic_matches += 1;
    }
    if title_hit {
      score += 8;
    }
    if tag_hit {
      score += 6;
    }
    if url_hit {
      score += 2;
    }
  }

  // The main subject is mandatory; visual attributes and scene descriptors
  // contribute to ranking but are not always present in public image metadata.
  // Requiring every term (for example both "woman" and "blonde") discarded
  // useful Openverse/Wikimedia hits whose tags described only the subject.
  let core_keywords = semantic_keywords.iter()
    .filter(|keyword| is_core_subject_keyword(keyword))
    .collect::<Vec<_>>();
  let core_matches = core_keywords.iter().filter(|keyword| {
    let aliases = keyword_aliases(keyword);
    aliases.iter().any(|alias| {
      title_words.iter().any(|word| word == alias)
        || tag_words.iter().any(|word| word == alias)
        || url_words.iter().any(|word| word == alias)
    })
  }).count();
  let required_core_matches = if core_keywords.len() > 1 { 2 } else { core_keywords.len() };
  let required_general_matches = if semantic_keywords.len() >= 2 { 2 } else { 1 };
  let matches_enough = if core_keywords.is_empty() {
    semantic_matches >= required_general_matches
  } else {
    core_matches >= required_core_matches
  };
  if !matches_enough || (semantic_keywords.is_empty() && score == 0) {
    return 0;
  }

  let phrase = normalized_words(query).join(" ");
  let title_phrase = normalized_words(&item.title).join(" ");
  if !phrase.is_empty() && title_phrase.contains(&phrase) {
    score += 10;
  }

  if let Some(age) = requested_age(query) {
    let metadata = format!("{} {}", item.title, item.tags.join(" ")).to_lowercase();
    if metadata.contains(&format!("{age}-year-old"))
      || metadata.contains(&format!("{age} year old"))
      || metadata.contains(&format!("{age}yo"))
    {
      score += 8;
    }
    if ["elderly", "senior", "historic", "historical", "antique"]
      .iter()
      .any(|hint| metadata.contains(hint))
    {
      score -= 5;
    }
  }

  score.max(1)
}

pub async fn run_search(cfg: &AppConfig, query: &str, mut opts: SearchOpts) -> SearchResult {
  let cl = client();
  let mut items = Vec::new();
  let mut seen = HashSet::new();
  let src = if opts.source.is_empty() { "all" } else { opts.source.as_str() };
  let safe = true;
  let lim = (if opts.limit > 0 { opts.limit } else { cfg.sources.default_limit }).clamp(1, 20);
  opts.limit = lim;
  let fallback_threshold = lim;

  if src == "all" || src == "local" {
    let local_hits = if cfg.sources.local_db_dir.trim().is_empty() {
      local_db::search_text(query, lim)
    } else {
      local_db::search_in_folder(query, lim, &cfg.sources.local_db_dir)
    };
    for local in local_hits {
      let tags = [local.tags, local.metadata]
        .into_iter()
        .filter(|value| !value.trim().is_empty())
        .collect::<Vec<_>>();
      items.push(SearchItem {
        url: local.path,
        thumb: local.preview_path,
        title: local.title,
        source: "Lokal-Archiv".into(),
        width: 0,
        height: 0,
        tags,
      });
    }
  }

  let use_web = (src == "all" && cfg.sources.web_search) || src == "web";
  let use_wiki = (src == "all" && cfg.sources.wikimedia) || src == "wikimedia";
  let use_open = (src == "all" && cfg.sources.openverse) || src == "openverse";
  let use_pexels = (src == "all" || src == "pexels") && !cfg.sources.pexels_api_key.trim().is_empty();
  let use_brave = (src == "all" || src == "brave") && !cfg.sources.brave_api_key.trim().is_empty();
  let use_custom_sources = (src == "all" || src == "custom") && !cfg.sources.custom_urls.is_empty();
  let variants = search_query_variants(query);
  let search_started = tokio::time::Instant::now();
  let search_budget = Duration::from_secs(18);

  for (variant_index, query_variant) in variants.into_iter().enumerate() {
    if search_started.elapsed() >= search_budget {
      break;
    }

    // Wikimedia is the dependable public archive fallback. Openverse remains
    // available, but its live API has recently reported uncached query timeouts;
    // cap that source tightly so it cannot stall the complete search.
    let remaining = search_budget.saturating_sub(search_started.elapsed());
    if remaining.is_zero() {
      break;
    }
    let openverse_timeout = remaining.min(Duration::from_secs(3));
    let wikimedia_timeout = remaining.min(Duration::from_secs(6));
    let (r_open, r_wiki) = tokio::join!(
      async {
        if use_open {
          tokio::time::timeout(openverse_timeout, search_openverse(&cl, &query_variant, &opts))
            .await
            .unwrap_or_default()
        } else {
          Vec::new()
        }
      },
      async {
        if use_wiki && variant_index == 0 {
          tokio::time::timeout(wikimedia_timeout, search_wikimedia(&cl, &query_variant, &opts))
            .await
            .unwrap_or_default()
        } else {
          Vec::new()
        }
      }
    );
    for item in r_open.into_iter().chain(r_wiki) {
      if seen.insert(item.url.clone()) { items.push(item); }
    }

    let relevant_web_count = usable_web_result_count(&items, query);
    let needs_fallback = relevant_web_count < fallback_threshold;

    let fallback_remaining = search_budget.saturating_sub(search_started.elapsed());
    if use_web && (src != "all" || needs_fallback) && !fallback_remaining.is_zero() {
      let fallback_timeout = fallback_remaining.min(Duration::from_secs(6));
      let fallback = tokio::time::timeout(
        fallback_timeout,
        search_ddg(&cl, &query_variant, safe, &opts),
      )
      .await
      .unwrap_or_default();
      for item in fallback {
        if seen.insert(item.url.clone()) { items.push(item); }
      }
    }
    if usable_web_result_count(&items, query) < fallback_threshold && use_pexels {
      let remaining = search_budget.saturating_sub(search_started.elapsed());
      if !remaining.is_zero() {
        let timeout = remaining.min(Duration::from_secs(5));
        let batch = tokio::time::timeout(timeout, search_pexels(&cl, &cfg.sources.pexels_api_key, &query_variant, &opts))
          .await.unwrap_or_default();
        for item in batch {
          if seen.insert(item.url.clone()) { items.push(item); }
        }
      }
    }
    if usable_web_result_count(&items, query) < fallback_threshold && use_brave {
      let remaining = search_budget.saturating_sub(search_started.elapsed());
      if !remaining.is_zero() {
        let timeout = remaining.min(Duration::from_secs(5));
        let batch = tokio::time::timeout(timeout, search_brave(&cl, &cfg.sources.brave_api_key, &query_variant, safe, &opts))
          .await.unwrap_or_default();
        for item in batch {
          if seen.insert(item.url.clone()) { items.push(item); }
        }
      }
    }
    if usable_web_result_count(&items, query) < fallback_threshold && (src == "all" || src == "custom") {
      for site in &cfg.sources.custom_urls {
        if usable_web_result_count(&items, query) >= fallback_threshold { break; }
        let site = site.trim();
        if !site.is_empty() {
          let remaining = search_budget.saturating_sub(search_started.elapsed());
          if remaining.is_zero() { break; }
          let timeout = remaining.min(Duration::from_secs(4));
          let batch = tokio::time::timeout(timeout, search_custom_site(&cl, site, &query_variant, safe, &opts))
            .await.unwrap_or_default();
          for item in batch {
            if seen.insert(item.url.clone()) { items.push(item); }
          }
        }
      }
    }
    let usable_count = items.iter().filter(|item| is_usable_search_item(item, query)).count();
    if usable_count >= lim { break; }
  }

  // Reject results with no subject/keyword overlap, then rank by title + provider
  // tags + filename. Keep the provider count so an API/network failure is not
  // incorrectly reported as a successful search with zero matches.
  let received_provider_count = items.iter()
    .filter(|item| !item.source.starts_with("Lokal-Archiv") && !item.source.starts_with("dHash"))
    .count();
  items.retain(|item| is_usable_search_item(item, query));
  items.sort_by(|left, right| item_relevance(right, query).cmp(&item_relevance(left, query)));
  items.truncate(lim);

  let message = if !items.is_empty() {
    String::new()
  } else if src == "local" {
    "Im lokalen Bilderkatalog wurden keine passenden Dateinamen oder Textmetadaten gefunden. Prüfe den ausgewählten Ordner und aktualisiere den Katalog.".to_string()
  } else if received_provider_count == 0 {
    if opts.license_free && !use_open && !use_wiki && !use_pexels {
      "Für die aktivierten Quellen liegen keine verlässlichen Lizenzdaten für kommerzielle Nutzung und Bearbeitung vor. Aktiviere Openverse oder Wikimedia bzw. nutze Pexels mit API-Schlüssel.".to_string()
    } else if !(use_web || use_wiki || use_open || use_pexels || use_brave || use_custom_sources) {
      "Es ist keine Bildquelle aktiviert. Aktiviere Openverse, Wikimedia oder Websuche in den Einstellungen.".to_string()
    } else {
      "Die aktivierten Bilddienste haben keine abrufbaren Treffer geliefert. Prüfe die Internetverbindung; öffentliche Dienste können Anfragen begrenzen oder vorübergehend blockieren.".to_string()
    }
  } else {
    format!("Die Bilddienste haben {received_provider_count} Treffer geliefert, aber keiner passte ausreichend zu den wichtigen Suchbegriffen. Verwende einen kürzeren oder allgemeineren Suchbegriff.")
  };

  SearchResult { query: query.into(), items, message }
}

fn encode_preview(bytes: &[u8], max_side: u32) -> Result<String, String> {
  // Use the same bounded decoder as local references, batch inputs and exports.
  let decoded = image_utils::decode_bytes(bytes)
    .map_err(|error| format!("Bilddaten sind kein unterstütztes oder zu großes Rasterbild: {error}"))?;
  let preview = decoded.thumbnail(max_side, max_side);
  let mut output = std::io::Cursor::new(Vec::new());
  if decoded.color().has_alpha() {
    preview.write_to(&mut output, image::ImageFormat::Png).map_err(|error| format!("PNG-Vorschau konnte nicht encodiert werden: {error}"))?;
    Ok(format!("data:image/png;base64,{}", B64.encode(output.into_inner())))
  } else {
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, if max_side > 1000 { 94 } else { 86 })
      .encode_image(&preview)
      .map_err(|error| format!("JPEG-Vorschau konnte nicht encodiert werden: {error}"))?;
    Ok(format!("data:image/jpeg;base64,{}", B64.encode(output.into_inner())))
  }
}

fn preview_cache_path(candidate: &str, kind: &str) -> PathBuf {
  let mut hasher = DefaultHasher::new();
  kind.hash(&mut hasher);
  candidate.hash(&mut hasher);
  std::env::temp_dir().join("KI-Bildstudio-Lokal").join("search-preview-cache")
    .join(format!("{kind}_{:016x}.data", hasher.finish()))
}

fn validate_data_url(value: &str) -> bool {
  let Some((header, payload)) = value.split_once(',') else { return false; };
  // The cache stores previews generated by encode_preview: PNG (8-byte
  // signature = 12 Base64 characters) or JPEG. Do not demand 16 characters
  // for PNG, because that would reject a perfectly valid signature-only
  // cache probe before image::guess_format can inspect it.
  let (expected_format, minimum_payload_len) = match header {
    "data:image/png;base64" => (image::ImageFormat::Png, 12),
    "data:image/jpeg;base64" => (image::ImageFormat::Jpeg, 4),
    _ => return false,
  };
  if payload.len() < minimum_payload_len || payload.len() % 4 != 0 {
    return false;
  }

  // Validate the Base64 alphabet and terminal padding without allocating or
  // decoding the complete cached image.
  let encoded = payload.as_bytes();
  let padding = encoded.iter().rev().take_while(|&&byte| byte == b'=').count();
  if padding > 2 {
    return false;
  }
  let content_len = encoded.len().saturating_sub(padding);
  if encoded[..content_len].iter().any(|&byte| {
    !matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/')
  }) || encoded[content_len..].iter().any(|&byte| byte != b'=') {
    return false;
  }

  // Inspect only a small, Base64-aligned prefix. Full decoding happens later
  // through the bounded shared decoder, avoiding a second full-size allocation.
  let sample_len = payload.len().min(128) / 4 * 4;
  let Ok(prefix) = B64.decode(&payload[..sample_len]) else { return false; };
  image::guess_format(&prefix).is_ok_and(|format| format == expected_format)
}

fn preview_cache_limit(kind: &str) -> u64 {
  if kind == "thumb" {
    8 * 1024 * 1024
  } else {
    112 * 1024 * 1024
  }
}

fn preview_cache_total_limit(kind: &str) -> u64 {
  if kind == "thumb" {
    192 * 1024 * 1024
  } else {
    512 * 1024 * 1024
  }
}

/// Keep the on-disk cache bounded. Only regular cache files belonging to the
/// requested cache kind are considered; unrelated temp files are untouched.
fn prune_preview_cache(kind: &str) {
  let directory = std::env::temp_dir()
    .join("KI-Bildstudio-Lokal")
    .join("search-preview-cache");
  let Ok(entries) = std::fs::read_dir(&directory) else { return; };

  let prefix = format!("{kind}_");
  let mut files = Vec::new();
  let mut total_bytes = 0_u64;
  for entry in entries.flatten() {
    let path = entry.path();
    if !path.is_file() || !path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(prefix.as_str()) && name.ends_with(".data")) {
      continue;
    }
    let Ok(metadata) = entry.metadata() else { continue; };
    let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
    total_bytes = total_bytes.saturating_add(metadata.len());
    files.push((path, metadata.len(), modified));
  }

  let limit = preview_cache_total_limit(kind);
  if total_bytes <= limit { return; }
  files.sort_by(|left, right| left.2.cmp(&right.2));
  for (path, size, _) in files {
    if total_bytes <= limit { break; }
    if std::fs::remove_file(path).is_ok() {
      total_bytes = total_bytes.saturating_sub(size);
    }
  }
}

fn read_preview_cache(candidate: &str, kind: &str) -> Option<String> {
  let path = preview_cache_path(candidate, kind);
  let metadata = std::fs::metadata(&path).ok()?;
  if metadata.len() > preview_cache_limit(kind) {
    let _ = std::fs::remove_file(&path);
    return None;
  }
  let age = metadata.modified().ok()?.elapsed().ok()?;
  if age > Duration::from_secs(7 * 24 * 60 * 60) { let _ = std::fs::remove_file(&path); return None; }
  let value = std::fs::read_to_string(&path).ok()?;
  if validate_data_url(&value) { Some(value) } else { let _ = std::fs::remove_file(path); None }
}

fn write_preview_cache(candidate: &str, kind: &str, data_url: &str) {
  if data_url.len() as u64 > preview_cache_limit(kind) {
    return;
  }
  let path = preview_cache_path(candidate, kind);
  if let Some(parent) = path.parent() {
    if std::fs::create_dir_all(parent).is_ok() {
      let temp_path = path.with_extension(format!("{}.part", std::process::id()));
      if std::fs::write(&temp_path, data_url).is_ok() {
        if std::fs::rename(&temp_path, &path).is_ok() {
          prune_preview_cache(kind);
        }
        let _ = std::fs::remove_file(&temp_path);
      }
    }
  }
}

async fn acquire_host_image_slot(candidate: &str) -> Option<tokio::sync::OwnedSemaphorePermit> {
  static HOST_LIMITS: OnceLock<tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>> = OnceLock::new();
  let host = url::Url::parse(candidate).ok()?.host_str()?.to_ascii_lowercase();
  let limits = HOST_LIMITS.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
  let semaphore = {
    let mut map = limits.lock().await;
    map.entry(host).or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(2))).clone()
  };
  semaphore.acquire_owned().await.ok()
}

async fn fetch_remote_image(cl: &reqwest::Client, candidate: &str, max_side: u32, max_bytes: usize, quick: bool) -> Result<String, String> {
  // Preview requests use short timeouts and one bounded retry; original-image
  // requests retain longer retries. A small per-host pool protects public image hosts.
  let _host_slot = acquire_host_image_slot(candidate).await;
  let referer = url::Url::parse(candidate).ok().map(|url| format!("{}://{}/", url.scheme(), url.host_str().unwrap_or_default()));
  let mut last_error = String::from("Bildserver antwortet nicht");
  let attempts = if quick { 2 } else { 4 };
  for attempt in 0..attempts {
    let mut request = cl.get(candidate)
      .timeout(if quick { Duration::from_secs(5) } else { Duration::from_secs(16) })
      // Do not request AVIF or SVG when the local decoder is not guaranteed to handle them.
      .header(reqwest::header::ACCEPT, "image/jpeg,image/png,image/webp,image/gif,image/bmp,image/*;q=0.8,*/*;q=0.5")
      .header(reqwest::header::ACCEPT_LANGUAGE, "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7")
      .header("Sec-Fetch-Dest", "image")
      .header("Sec-Fetch-Mode", "no-cors");
    if let Some(value) = &referer { request = request.header(reqwest::header::REFERER, value); }

    match request.send().await {
      Ok(response) => {
        let status = response.status();
        if !status.is_success() {
          last_error = format!("Bildserver antwortet mit HTTP {status}");
          if status.as_u16() == 429 {
            // A quick thumbnail must not hammer a host that has already asked
            // us to slow down. The alternate URL can still be tried by the caller.
            if quick { break; }
            let retry_after = response.headers().get(reqwest::header::RETRY_AFTER)
              .and_then(|value| value.to_str().ok())
              .and_then(|value| value.parse::<u64>().ok());
            let Some(seconds) = retry_after else {
              last_error = format!("Bildserver antwortet mit HTTP {status}; erneuter Abruf wird wegen Rate-Limit ausgelassen");
              break;
            };
            if seconds > 30 || attempt + 1 >= attempts { break; }
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            continue;
          }
          if status.as_u16() == 408 || status.is_server_error() {
            let retry_after = response.headers().get(reqwest::header::RETRY_AFTER)
              .and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<u64>().ok())
              .map(|seconds| Duration::from_secs(seconds.min(12)))
              .unwrap_or_else(|| Duration::from_millis(if quick { 450 } else { match attempt { 0 => 1500, 1 => 3000, _ => 6000 } }));
            if attempt + 1 < attempts { tokio::time::sleep(retry_after).await; continue; }
          }
          break;
        }
        if response.content_length().is_some_and(|size| size > max_bytes as u64) {
          last_error = format!("Bilddatei ist zu groß (mehr als {} MB)", max_bytes / (1024 * 1024));
          break;
        }
        let content_type = response.headers().get(reqwest::header::CONTENT_TYPE)
          .and_then(|value| value.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        let media_type = content_type.split(';').next().unwrap_or("").trim();
        if media_type.contains("text/html") || media_type.contains("application/json") ||
            (media_type.starts_with("image/") && !is_supported_raster_mime(media_type)) {
          last_error = format!("Bildserver lieferte statt eines unterstützten Rasterbildes {content_type}");
          break;
        }
        let mut response = response;
        let mut bytes = Vec::with_capacity(response.content_length().unwrap_or(0).min(max_bytes as u64) as usize);
        let mut too_large = false;
        let mut transfer_error = None;
        loop {
          match response.chunk().await {
            Ok(Some(chunk)) => {
              if bytes.len().saturating_add(chunk.len()) > max_bytes { too_large = true; break; }
              bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(error) => {
              transfer_error = Some(format!("Bildübertragung fehlgeschlagen: {error}"));
              break;
            }
          }
        }
        if too_large {
          last_error = format!("Bilddatei ist zu groß (mehr als {} MB)", max_bytes / (1024 * 1024));
        } else if let Some(error) = transfer_error {
          // Never decode a partial response. Keep the final transport error;
          // an earlier failed attempt may still be recovered by the next one.
          if attempt + 1 >= attempts {
            last_error = error;
          }
        } else if !bytes.is_empty() {
          return encode_preview(&bytes, max_side);
        } else {
          last_error = "Leere Bildantwort".into();
        }
      }
      Err(error) => last_error = format!("Verbindung zum Bildserver fehlgeschlagen: {error}"),
    }
    if attempt + 1 < attempts { tokio::time::sleep(Duration::from_millis(if quick { 400 } else { 450 * (attempt as u64 + 1) })).await; }
  }
  Err(last_error)
}

fn ordered_image_candidates<'a>(primary: &'a str, fallback: &'a str) -> Vec<&'a str> {
  // The caller supplies the requested resource first. For quick previews this is
  // the thumbnail URL; for zoom/reference loading it is the original image URL.
  let mut candidates = Vec::with_capacity(2);
  for candidate in [primary, fallback] {
    if !candidate.trim().is_empty() && !candidates.iter().any(|existing| *existing == candidate) {
      candidates.push(candidate);
    }
  }
  candidates
}

async fn fetch_image_mode(url: &str, fallback: &str, max_side: u32, max_bytes: usize, cache_kind: &str, quick: bool) -> Result<String, String> {
  let candidates = ordered_image_candidates(url, fallback);
  let cl = client();
  let mut errors = Vec::new();
  let mut throttled_host: Option<String> = None;
  for candidate in candidates {
    if let Some(host) = url::Url::parse(candidate).ok().and_then(|parsed| parsed.host_str().map(str::to_ascii_lowercase)) {
      if throttled_host.as_deref() == Some(host.as_str()) {
        errors.push(format!("Bildserver {host} wurde wegen HTTP 429 nicht erneut angefragt"));
        continue;
      }
    }
    if candidate.starts_with("http://") || candidate.starts_with("https://") {
      if let Some(cached) = read_preview_cache(candidate, cache_kind) { return Ok(cached); }
    }
    if candidate.starts_with("data:image/") {
      let Some((header, payload)) = candidate.split_once(',') else { errors.push("Ungültige Bild-Daten-URL".to_string()); continue; };
      if !header.contains(";base64") { errors.push("Nicht unterstützte Bild-Daten-URL".to_string()); continue; }
      match image_utils::decode_base64_bounded(payload).and_then(|bytes| {
        if bytes.len() > max_bytes {
          return Err(format!("Bilddaten überschreiten die erlaubte Größe von {} MB", max_bytes / (1024 * 1024)));
        }
        encode_preview(&bytes, max_side)
      }) {
        Ok(data) => return Ok(data),
        Err(error) => errors.push(error),
      }
      continue;
    }

    let path_text = candidate.strip_prefix("file://").unwrap_or(candidate);
    let path = Path::new(path_text);
    if path.is_file() {
      let local_result = (|| {
        let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
        if metadata.len() > max_bytes as u64 {
          return Err(format!("Lokale Bilddatei ist größer als {} MB", max_bytes / (1024 * 1024)));
        }
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        encode_preview(&bytes, max_side)
      })();
      match local_result {
        Ok(data) => return Ok(data),
        Err(error) => errors.push(format!("{}: {error}", path.display())),
      }
      continue;
    }
    if candidate.starts_with("http://") || candidate.starts_with("https://") {
      match fetch_remote_image(&cl, candidate, max_side, max_bytes, quick).await {
        Ok(data) => { write_preview_cache(candidate, cache_kind, &data); return Ok(data); }
        Err(error) => {
          if error.contains("HTTP 429") {
            throttled_host = url::Url::parse(candidate).ok().and_then(|parsed| parsed.host_str().map(str::to_ascii_lowercase));
          }
          errors.push(error);
        }
      }
    }
  }
  Err(errors.into_iter().last().unwrap_or_else(|| "Bild konnte nicht geladen werden".into()))
}

pub async fn fetch_image_b64(url: &str, fallback: &str) -> Result<String, String> {
  fetch_image_mode(url, fallback, 480, 5 * 1024 * 1024, "thumb", true).await
}

pub async fn fetch_image_full_b64(url: &str, fallback: &str) -> Result<String, String> {
  fetch_image_mode(url, fallback, 4096, 80 * 1024 * 1024, "full", false).await
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn duckduckgo_token_parser_accepts_quoted_and_unquoted_tokens() {
    assert_eq!(extract_vqd_token(r#"window.vqd="4-1234567890123456789";"#), Some("4-1234567890123456789".into()));
    assert_eq!(extract_vqd_token("vqd=token-value-123&ia=images"), Some("token-value-123".into()));
    assert_eq!(extract_vqd_token(r#"{"vqd":"json-token-456"}"#), Some("json-token-456".into()));
    assert_eq!(extract_vqd_token("page without a token"), None);
  }

  #[test]
  fn duckduckgo_response_skips_rows_without_image_urls() {
    let response: DdgResp = serde_json::from_str(
      r#"{"results":[{"image":"https://example.test/a.jpg","title":"A"},{"title":"missing image"}]}"#,
    ).unwrap();
    assert_eq!(response.results.len(), 2);
    assert!(response.results[1].image.is_none());
  }

  #[test]
  fn age_shorthand_keeps_all_descriptive_terms() {
    let variants = search_query_variants("frau 20j blond");
    assert!(variants.iter().any(|value| value == "20 year old woman blonde"));
    assert!(variants.iter().any(|value| value == "woman blonde"));
    assert_eq!(variants.first().map(String::as_str), Some("woman blonde"));
    assert!(variants.iter().any(|value| value == "woman blonde portrait"));
    assert!(variants.len() <= 4);
  }

  #[test]
  fn age_shorthand_supports_reversed_order() {
    let variants = search_query_variants("20j frau mit blauen augen");
    assert!(variants.iter().any(|value| value == "20 year old woman mit blauen augen"));
  }

  #[test]
  fn natural_german_age_phrase_is_normalized() {
    let variants = search_query_variants("frau 20 jahre blond");
    assert!(variants.iter().any(|value| value == "20 year old woman blond" || value == "20 year old woman blonde"));
    assert_eq!(requested_age("frau 20 jahre blond"), Some(20));
    assert_eq!(requested_age("20 jahre frau"), Some(20));
  }

  #[test]
  fn english_natural_age_phrase_is_recognized() {
    assert_eq!(requested_age("20 year old woman blonde"), Some(20));
    let variants = search_query_variants("20 year old woman blonde");
    assert!(variants.iter().any(|value| value.contains("20 year old woman")));
    assert_eq!(query_keywords("20 year old woman blonde"), vec!["frau", "blonde"]);
  }

  #[test]
  fn explicitly_wrong_age_is_rejected() {
    let query = "frau 20 jahre";
    let wrong = SearchItem { url: "https://example.test/portrait.jpg".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Frau aus Worpswede, 87 Jahre alt".into(), source: "Wikimedia".into(), width: 800, height: 600, tags: vec!["woman".into()] };
    assert_eq!(item_relevance(&wrong, query), 0);
  }

  #[test]
  fn relevance_prefers_both_requested_visual_terms() {
    let query = "frau 20j blond";
    let relevant = SearchItem { url: "https://example.test/blonde-woman.jpg".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Young portrait".into(), source: "Openverse".into(), width: 800, height: 600, tags: vec!["blonde".into(), "woman".into(), "portrait".into()] };
    let unrelated = SearchItem { url: "https://example.test/ceremony.jpg".into(), thumb: "https://example.test/thumb2.jpg".into(), title: "Old woman at a ceremony".into(), source: "Openverse".into(), width: 800, height: 600, tags: vec!["historic".into(), "building".into()] };
    assert!(item_relevance(&relevant, query) > item_relevance(&unrelated, query));
  }

  #[test]
  fn preview_cache_validator_checks_only_a_small_image_signature() {
    let encoded_signature = B64.encode(b"\x89PNG\r\n\x1a\n");
    assert_eq!(encoded_signature.len(), 12);
    let png = format!("data:image/png;base64,{encoded_signature}");
    assert!(validate_data_url(&png));
    assert!(!validate_data_url(&format!("data:image/jpeg;base64,{encoded_signature}")));
    let jpeg_header = B64.encode([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, b'J', b'F', b'I', b'F']);
    assert!(validate_data_url(&format!("data:image/jpeg;base64,{jpeg_header}")));
    assert!(!validate_data_url("data:image/png;base64,not-valid-base64"));
    assert!(!validate_data_url("data:image/svg+xml;base64,PHN2Zy8+"));
  }

  #[test]
  fn thumbnail_requests_try_small_preview_before_original() {
    // fetch_image_b64 receives (thumbnail, original); full-image loading receives
    // (original, thumbnail). In both cases the primary argument must be first.
    assert_eq!(ordered_image_candidates("thumb.jpg", "full.jpg"), vec!["thumb.jpg", "full.jpg"]);
    assert_eq!(ordered_image_candidates("full.jpg", "thumb.jpg"), vec!["full.jpg", "thumb.jpg"]);
    assert_eq!(ordered_image_candidates("same.jpg", "same.jpg"), vec!["same.jpg"]);
  }

  #[test]
  fn quick_preview_uses_thumbnail_as_primary_fetch_candidate() {
    let candidates = ordered_image_candidates("https://cdn.example/thumb.jpg", "https://cdn.example/full.jpg");
    assert_eq!(candidates.first().copied(), Some("https://cdn.example/thumb.jpg"));
  }

  #[test]
  fn commercial_editable_license_filter_accepts_cc0_cc_by_and_public_domain() {
    assert!(is_commercial_editable_license("CC0 1.0", "Public Domain Dedication"));
    assert!(is_commercial_editable_license("CC BY-SA 4.0", "Attribution-ShareAlike"));
    assert!(is_commercial_editable_license("Public domain", "Public domain"));
  }

  #[test]
  fn commercial_editable_license_filter_rejects_nc_and_nd() {
    assert!(!is_commercial_editable_license("CC BY-NC 4.0", "Attribution-NonCommercial"));
    assert!(!is_commercial_editable_license("CC BY-ND 4.0", "Attribution-NoDerivatives"));
    assert!(!is_commercial_editable_license("", ""));
  }

  #[test]
  fn unsupported_document_mime_types_are_not_image_results() {
    assert!(is_supported_raster_mime("image/jpeg"));
    assert!(is_supported_raster_mime("image/png"));
    assert!(!is_supported_raster_mime("image/vnd.djvu"));
    assert!(!is_supported_raster_mime("image/svg+xml"));
    assert!(!is_supported_raster_mime("application/pdf"));
  }

  #[test]
  fn document_and_brand_assets_are_not_mixed_into_photo_searches() {
    let document = SearchItem { url: "https://example.test/scan.djvu".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Frau im Archiv".into(), source: "Wikimedia".into(), width: 0, height: 0, tags: Vec::new() };
    assert!(!keep_search_item(&document, "frau 20j blond"));
    let raster_preview_of_document = SearchItem { url: "https://example.test/preview.jpg".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Steig Frau Auguste Pattberg.djvu".into(), source: "Wikimedia".into(), width: 1200, height: 800, tags: Vec::new() };
    assert!(!keep_search_item(&raster_preview_of_document, "frau 20j blond"));
    let logo = SearchItem { url: "https://example.test/logo.png".into(), thumb: "https://example.test/logo-thumb.png".into(), title: "Website Logo".into(), source: "Websuche".into(), width: 512, height: 512, tags: Vec::new() };
    assert!(!keep_search_item(&logo, "frau 20j blond"));
    let local_icon = SearchItem { url: "C:/KI/Bilder/app_icon.png".into(), thumb: "C:/KI/Bilder/app_icon.png".into(), title: "app_icon.png".into(), source: "Lokal-Archiv".into(), width: 256, height: 256, tags: Vec::new() };
    assert!(!keep_search_item(&local_icon, "frau 20j blond"));
    assert!(keep_search_item(&logo, "Bytebeat Flux logo"));
  }

  #[test]
  fn primary_subject_can_match_when_optional_visual_attribute_is_not_tagged() {
    let subject_only = SearchItem {
      url: "https://example.test/portrait.jpg".into(),
      thumb: "https://example.test/portrait-thumb.jpg".into(),
      title: "Woman outdoors".into(),
      source: "Openverse".into(),
      width: 1200,
      height: 800,
      tags: vec!["female".into(), "person".into()],
    };
    assert!(item_relevance(&subject_only, "Frau 20 Jahre blond") > 0);
  }

  #[test]
  fn a_matching_attribute_does_not_replace_the_required_subject() {
    let attribute_only = SearchItem {
      url: "https://example.test/blonde-landscape.jpg".into(),
      thumb: "https://example.test/blonde-landscape-thumb.jpg".into(),
      title: "Blonde landscape".into(),
      source: "Openverse".into(),
      width: 1200,
      height: 800,
      tags: vec!["blonde".into()],
    };
    assert_eq!(item_relevance(&attribute_only, "Frau 20 Jahre blond"), 0);
  }

  #[test]
  fn fallback_count_ignores_relevant_but_unusable_brand_assets() {
    let logo = SearchItem {
      url: "https://example.test/company-logo.jpg".into(),
      thumb: "https://example.test/company-logo-thumb.jpg".into(),
      title: "Woman portrait logo".into(),
      source: "Openverse".into(),
      width: 1200,
      height: 800,
      tags: vec!["woman".into(), "portrait".into()],
    };
    assert!(!is_usable_search_item(&logo, "woman portrait"));
    assert_eq!(usable_web_result_count(&[logo], "woman portrait"), 0);
  }

  #[test]
  fn clipart_query_does_not_inject_a_logo_term() {
    assert_eq!(q_with_type("Wartburg", "clipart"), "Wartburg vector illustration");
  }

  #[test]
  fn age_intent_ranks_young_adult_portraits_above_historical_old_people() {
    let query = "frau 20j blond";
    assert_eq!(requested_age(query), Some(20));
    let exact = SearchItem { url: "https://example.test/portrait.jpg".into(), thumb: "https://example.test/portrait-thumb.jpg".into(), title: "20-year-old blonde woman".into(), source: "Openverse".into(), width: 800, height: 600, tags: vec!["portrait".into()] };
    let unrelated = SearchItem { url: "https://example.test/archive.jpg".into(), thumb: "https://example.test/archive-thumb.jpg".into(), title: "Old woman at a ceremony".into(), source: "Openverse".into(), width: 800, height: 600, tags: vec!["historic".into(), "building".into()] };
    assert!(item_relevance(&exact, query) > item_relevance(&unrelated, query));
  }

  #[test]
  fn german_subject_terms_match_english_openverse_tags() {
    let item = SearchItem { url: "https://example.test/car.jpg".into(), thumb: "https://example.test/car-thumb.jpg".into(), title: "Classic vehicle".into(), source: "Openverse".into(), width: 1200, height: 800, tags: vec!["automobile".into(), "classic car".into(), "Trabant".into()] };
    assert!(item_relevance(&item, "Auto Trabant") > 0);
  }

  #[test]
  fn oldtimer_search_matches_wikimedia_style_category_tags() {
    let item = SearchItem { url: "https://example.test/vehicle.jpg".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Historic vehicle".into(), source: "Wikimedia".into(), width: 1200, height: 800, tags: vec!["Classic cars".into(), "Vintage automobiles".into()] };
    assert!(item_relevance(&item, "Oldtimer") > 0);
  }

  #[test]
  fn exact_wartburg_model_search_rejects_generic_car_metadata() {
    let generic = SearchItem { url: "https://example.test/car.jpg".into(), thumb: "https://example.test/thumb.jpg".into(), title: "Classic car".into(), source: "Wikimedia".into(), width: 1200, height: 800, tags: vec!["automobile".into(), "vintage".into()] };
    let exact = SearchItem { url: "https://example.test/wartburg-353.jpg".into(), thumb: "https://example.test/thumb2.jpg".into(), title: "Wartburg 353 classic car".into(), source: "Wikimedia".into(), width: 1200, height: 800, tags: vec!["Wartburg".into(), "car".into()] };
    assert_eq!(item_relevance(&generic, "Wartburg 353"), 0);
    assert!(item_relevance(&exact, "Wartburg 353") > 0);
  }

  #[test]
  fn german_weather_term_matches_english_tags() {
    let item = SearchItem { url: "https://example.test/dog-snow.jpg".into(), thumb: "https://example.test/dog-snow-thumb.jpg".into(), title: "Dog in winter".into(), source: "Openverse".into(), width: 1200, height: 800, tags: vec!["dog".into(), "snow".into(), "winter".into()] };
    assert!(item_relevance(&item, "Hund im Schnee") > 0);
  }

  #[test]
  fn model_numbers_are_kept_as_search_terms() {
    assert!(query_keywords("Trabant 601").contains(&"601".to_string()));
  }

  #[test]
  fn multi_keyword_queries_need_two_metadata_matches() {
    let one_term = SearchItem { url: "https://example.test/forest.jpg".into(), thumb: "https://example.test/forest-thumb.jpg".into(), title: "Trabant parked".into(), source: "Openverse".into(), width: 1200, height: 800, tags: vec!["classic car".into()] };
    assert_eq!(item_relevance(&one_term, "Trabant 601 in Dresden"), 0);
  }

  #[test]
  fn unrelated_search_results_are_rejected() {
    let item = SearchItem { url: "https://example.test/forest.jpg".into(), thumb: "https://example.test/forest-thumb.jpg".into(), title: "Forest trees".into(), source: "Openverse".into(), width: 1200, height: 800, tags: vec!["nature".into(), "woodland".into()] };
    assert_eq!(item_relevance(&item, "Trabant 601"), 0);
  }

  #[test]
  fn custom_sources_reject_onion_and_loopback_hosts_but_allow_public_hosts() {
    assert!(is_disallowed_custom_host("example.onion"));
    assert!(is_disallowed_custom_host("localhost"));
    assert!(is_disallowed_custom_host("127.0.0.1"));
    assert!(is_disallowed_custom_host("::1"));
    assert!(!is_disallowed_custom_host("commons.wikimedia.org"));
  }
}
