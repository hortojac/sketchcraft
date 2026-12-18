//! The plugin library at trysketchcraft.com (#590, #594): what Manage plugins › Browse shows and installs from.
//!
//! The site publishes `plugins/index.json`: one entry per plugin, with its version, the SketchCraft it needs, a tier
//! (official, reviewed, community), its zip's address, size and SHA-256, its pictures and the web hosts it names. The app
//! reads it (keeping the last copy, so Browse works offline), matches it with what is installed (updates, a `requires`
//! too new for this app, hosts an update would add), and installs a plugin by downloading its zip, refusing it unless
//! the size and SHA-256 match the entry, and then installing it the way Install from file does (so the person sees the
//! same preview). Downloads come only from the library's own host, https, no redirects.
//!
//! These are the person's (the app's) commands only: plugins and agents can't call them (core/src/policy.rs).
//! `SKETCHCRAFT_PLUGIN_LIBRARY` may name a local folder that stands in for the site (tests, and trying a library
//! before it is published): its index.json, and the files the entries name, read from that folder.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Where the library lives. Every address in it must be on this host, under PATH.
pub const HOST: &str = "trysketchcraft.com";
const BASE: &str = "https://trysketchcraft.com/plugins/";
const INDEX: &str = "index.json";
/// A bigger index than this isn't one.
const MAX_INDEX_BYTES: usize = 4 << 20;
/// At most this many plugins are read from it.
const MAX_ENTRIES: usize = 2000;
/// Pictures a plugin may show, and the largest one.
const MAX_PICTURES: usize = 6;
const MAX_PICTURE_BYTES: usize = 3 << 20;
const MAX_TAGS: usize = 8;
const MAX_COMMANDS: usize = 16;
/// The tiers, most trusted first. An entry with no tier (or one not listed) is community.
const TIERS: [&str; 3] = ["official", "reviewed", "community"];

/// The folder (in the Plugins folder, hidden from the plugin list) that keeps the last index and the pictures.
fn cache_dir() -> PathBuf {
    crate::plugins::dir().join(".library")
}

/// The ids of plugins installed from the library, kept beside the last index: only these are offered updates (#590).
const FROM_LIBRARY: &str = "installed.json";

fn from_library() -> std::collections::HashSet<String> {
    std::fs::read(cache_dir().join(FROM_LIBRARY)).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok()).unwrap_or_default().into_iter().collect()
}

/// Remember that `id` came from the library, and forget ids no longer installed (so a plugin removed and put back by hand isn't).
fn note_from_library(id: &str) {
    let installed = crate::plugins::list();
    let here = |x: &str| installed["plugins"].as_array().is_some_and(|a| a.iter().any(|p| p["id"] == x));
    let mut ids: Vec<String> = from_library().into_iter().filter(|x| x != id && here(x)).collect();
    ids.push(id.to_string());
    ids.sort();
    std::fs::create_dir_all(cache_dir()).ok();
    crate::safety::write_atomic(&cache_dir().join(FROM_LIBRARY), json!(ids).to_string().as_bytes()).ok();
}

/// A local folder standing in for the site, when SKETCHCRAFT_PLUGIN_LIBRARY names one.
fn local_library() -> Option<PathBuf> {
    std::env::var_os("SKETCHCRAFT_PLUGIN_LIBRARY").map(PathBuf::from).filter(|p| p.is_dir())
}

/// The file name a library address points at: `https://trysketchcraft.com/plugins/<name>`, a plain name (letters,
/// digits, dot, dash, underscore; no folders), or None for anything else.
fn library_file(url: &str) -> Option<&str> {
    let name = url.strip_prefix(BASE)?;
    let plain = !name.is_empty() && name.len() <= 120 && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    plain.then_some(name)
}

/// Download a library address (or read it from the local stand-in).
fn get(url: &str, max: usize) -> Result<Vec<u8>> {
    let Some(name) = library_file(url) else { bail!("not an address in the plugin library: {}", short(url)) };
    let bytes = match local_library() {
        Some(dir) => std::fs::read(dir.join(name)).with_context(|| format!("the plugin library has no {name}"))?,
        None => crate::plugnet::download_official("library", url)?,
    };
    if bytes.len() > max {
        bail!("{name} is bigger than the plugin library allows");
    }
    Ok(bytes)
}

/// `s` without control and invisible characters, at most `max` characters.
pub(crate) fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() && !crate::text::is_format_char(*c) && !crate::text::is_invisible_filler(*c)).take(max).collect()
}

/// A name or address for a message: cleaned, at most 120 characters.
pub(crate) fn short(s: &str) -> String {
    clean(s, 120)
}

/// Text from the index: a string, cleaned of control and invisible characters, at most `max` characters.
pub(crate) fn text(v: &Value, max: usize) -> Option<String> {
    let s = clean(v.as_str()?.trim(), max);
    (!s.is_empty()).then_some(s)
}

pub(crate) fn plain_id(id: &str) -> bool {
    (1..=60).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !id.starts_with('-')
}

/// One index entry, checked: None when it is missing something it needs or names a zip off the library's host.
fn entry(v: &Value) -> Option<Value> {
    let id = v["id"].as_str().filter(|id| plain_id(id))?;
    let name = text(&v["name"], 80)?;
    let version = v["version"].as_str().filter(|s| crate::plugins::parse_version(s).is_some())?;
    let requires = match v.get("requires") {
        None | Some(Value::Null) => None,
        Some(r) => Some(r.as_str().filter(|s| crate::plugins::parse_version(s).is_some())?),
    };
    let url = v["url"].as_str().filter(|u| library_file(u).is_some_and(|n| n.ends_with(".zip")))?;
    let sha = v["sha256"].as_str().filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))?;
    let size = v["size"].as_u64().filter(|&n| n > 0 && n as usize <= crate::plugins::MAX_ZIP)?;
    let tier = v["tier"].as_str().filter(|t| TIERS.contains(t)).unwrap_or("community");
    let list = |key: &str, max: usize, each: usize| -> Vec<String> { v[key].as_array().map(|a| a.iter().filter_map(|x| text(x, each)).take(max).collect()).unwrap_or_default() };
    let pictures: Vec<String> = v["pictures"]
        .as_array()
        .map(|a| a.iter().filter_map(|p| p.as_str()).filter(|p| library_file(p).is_some_and(|n| [".jpg", ".jpeg", ".png", ".webp"].iter().any(|e| n.to_ascii_lowercase().ends_with(e)))).take(MAX_PICTURES).map(String::from).collect())
        .unwrap_or_default();
    let hosts: Vec<String> = crate::plugnet::hosts_of(&json!({"network": v["hosts"]}));
    Some(json!({
        "id": id,
        "name": name,
        "version": version,
        "requires": requires,
        "author": text(&v["author"], 60).unwrap_or_else(|| "unknown".into()),
        "tier": tier,
        "description": text(&v["description"], 600).unwrap_or_default(),
        "summary": text(&v["summary"], 160).or_else(|| text(&v["description"], 160)).unwrap_or_default(),
        "tags": list("tags", MAX_TAGS, 30),
        "commands": list("commands", MAX_COMMANDS, 80),
        "changes": text(&v["changes"], 300),
        "featured": v["featured"].as_bool().unwrap_or(false),
        "url": url,
        "sha256": sha,
        "size": size,
        "pictures": pictures,
        "hosts": hosts,
    }))
}

/// The entries of an index (each checked; ids after the first of a kind are dropped) and how many were left out.
pub fn parse(bytes: &[u8]) -> Result<(Vec<Value>, usize)> {
    let v: Value = serde_json::from_slice(bytes).context("the plugin library's index isn't valid JSON")?;
    let Some(items) = v["plugins"].as_array() else { bail!("the plugin library's index has no plugins list") };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut skipped = 0;
    for it in items.iter().take(MAX_ENTRIES) {
        match entry(it) {
            Some(e) if seen.insert(e["id"].as_str().unwrap_or_default().to_string()) => out.push(e),
            _ => skipped += 1,
        }
    }
    Ok((out, skipped + items.len().saturating_sub(MAX_ENTRIES)))
}

/// The library matched with what is installed: for each entry its installed version (or null), whether the library has
/// a newer one, whether this app is new enough (and why not), and the hosts it names that the installed copy doesn't.
fn matched(entries: Vec<Value>) -> Vec<Value> {
    let installed = crate::plugins::list();
    let mine: std::collections::HashMap<String, &Value> = installed["plugins"].as_array().map(|a| a.iter().filter_map(|p| Some((p["id"].as_str()?.to_string(), p))).collect()).unwrap_or_default();
    let library_ids = from_library();
    entries
        .into_iter()
        .map(|mut e| {
            let have = mine.get(e["id"].as_str().unwrap_or_default());
            let have_version = have.and_then(|p| p["version"].as_str()).map(String::from);
            let newer = match (have_version.as_deref().and_then(crate::plugins::parse_version), e["version"].as_str().and_then(crate::plugins::parse_version)) {
                (Some(a), Some(b)) => b > a,
                _ => false,
            };
            let had: Vec<String> = have.and_then(|p| p["network"].as_array()).map(|a| a.iter().filter_map(|h| h.as_str().map(String::from)).collect()).unwrap_or_default();
            let new_hosts: Vec<Value> = e["hosts"].as_array().map(|a| a.iter().filter(|h| !had.iter().any(|x| Some(x.as_str()) == h.as_str())).cloned().collect()).unwrap_or_default();
            let why = if e["requires"].is_null() { None } else { crate::plugins::requires_problem(&json!({"requires": e["requires"]}), e["name"].as_str().unwrap_or_default()) };
            e["installed"] = json!(have_version);
            e["builtin"] = json!(have.is_some_and(|p| p["builtin"] == true));
            e["update"] = json!(newer);
            e["from_library"] = json!(have.is_some() && library_ids.contains(e["id"].as_str().unwrap_or_default()));
            e["fits"] = json!(why.is_none());
            e["why"] = json!(why);
            e["new_hosts"] = json!(if have.is_some() { new_hosts } else { Vec::new() });
            e
        })
        .collect()
}

/// The library, fresh from the site when it can be reached and otherwise the copy kept from last time (`offline`: true,
/// with `error` saying why). An error only when neither is there.
pub fn library() -> Result<Value> {
    let cache = cache_dir().join(INDEX);
    let (bytes, offline, error) = match get(&format!("{BASE}{INDEX}"), MAX_INDEX_BYTES).and_then(|b| parse(&b).map(|_| b)) {
        Ok(b) => {
            std::fs::create_dir_all(cache_dir()).ok();
            crate::safety::write_atomic(&cache, &b).ok();
            (b, false, None)
        }
        Err(e) => match std::fs::read(&cache) {
            Ok(b) => (b, true, Some(e.to_string())),
            Err(_) => bail!("couldn't reach the plugin library ({e})"),
        },
    };
    let (entries, skipped) = parse(&bytes)?;
    let checked = std::fs::metadata(&cache).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    Ok(json!({"plugins": matched(entries), "offline": offline, "error": error, "skipped": skipped, "checked": checked}))
}

/// The entry for `id` in the library kept from the last look (or a fresh look when there is none).
fn entry_for(id: &str) -> Result<Value> {
    let bytes = match std::fs::read(cache_dir().join(INDEX)) {
        Ok(b) => b,
        Err(_) => {
            library()?;
            std::fs::read(cache_dir().join(INDEX))?
        }
    };
    let (entries, _) = parse(&bytes)?;
    entries.into_iter().find(|e| e["id"] == id).with_context(|| format!("{} isn't in the plugin library", short(id)))
}

/// Download `id`'s zip from the library, refuse it unless its size and SHA-256 are the entry's, and install it as Install
/// from file does (`preview`: describe it and install nothing). The zip must be the plugin the entry says it is.
pub fn install(id: &str, preview: bool, replace: bool) -> Result<Value> {
    let e = entry_for(id)?;
    let url = e["url"].as_str().unwrap_or_default();
    let bytes = get(url, crate::plugins::MAX_ZIP)?;
    if bytes.len() as u64 != e["size"].as_u64().unwrap_or(0) || crate::safety::sha256_hex(&bytes) != e["sha256"].as_str().unwrap_or_default() {
        bail!("the download of {} doesn't match the plugin library's fingerprint, so it wasn't installed", e["name"].as_str().unwrap_or(id));
    }
    let name = format!("{id}.zip");
    let about = crate::plugins::install(&bytes, Some(&name), &crate::plugins::InstallOpts { preview: true, replace })?;
    if about["id"] != id {
        bail!("the plugin library's {} download holds another plugin ({}), so it wasn't installed", short(id), short(about["id"].as_str().unwrap_or("?")));
    }
    if about["version"] != e["version"] {
        bail!("the plugin library lists {} {} but its download is version {}, so it wasn't installed", short(id), e["version"].as_str().unwrap_or("?"), short(about["version"].as_str().unwrap_or("?")));
    }
    if let Some(extra) = hosts_not_listed(&about, &e) {
        bail!("{} would download from {}, which the plugin library's entry doesn't list, so it wasn't installed", e["name"].as_str().unwrap_or(id), short(&extra));
    }
    let mut out = if preview { about } else { crate::plugins::install(&bytes, Some(&name), &crate::plugins::InstallOpts { preview: false, replace })? };
    if !preview {
        note_from_library(id);
    }
    out["tier"] = e["tier"].clone();
    out["library"] = json!(true);
    Ok(out)
}

/// The first web address the downloaded plugin's own plugin.json names (`about["network"]`) that the library's entry doesn't.
/// The entry's list is what the person is shown, and what decides whether an update may go in by itself, so the zip may not
/// name more than it (a zip that did could add hosts without the question being asked).
fn hosts_not_listed(about: &Value, entry: &Value) -> Option<String> {
    let listed: Vec<&str> = entry["hosts"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    about["network"].as_array()?.iter().filter_map(Value::as_str).find(|h| !listed.contains(h)).map(String::from)
}

/// Picture `n` of `id` (from the library, kept after the first look) as a data: URL the page can show.
pub fn picture(id: &str, n: usize) -> Result<Value> {
    use base64::Engine as _;
    let e = entry_for(id)?;
    let Some(url) = e["pictures"].as_array().and_then(|a| a.get(n)).and_then(|u| u.as_str()) else { bail!("{} has no picture {n}", short(id)) };
    let name = library_file(url).unwrap_or_default();
    let kept = cache_dir().join("pictures").join(name);
    let bytes = match std::fs::read(&kept) {
        Ok(b) => b,
        Err(_) => {
            let b = get(url, MAX_PICTURE_BYTES)?;
            std::fs::create_dir_all(kept.parent().unwrap_or(Path::new("."))).ok();
            crate::safety::write_atomic(&kept, &b).ok();
            b
        }
    };
    let kind = match bytes.as_slice() {
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => bail!("that picture isn't a JPEG, PNG or WebP"),
    };
    Ok(json!({"data": format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes))}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Value {
        json!({"id": "terrain-builder", "name": "Terrain builder", "version": "1.0.0", "requires": "0.3.18", "tier": "official",
               "url": "https://trysketchcraft.com/plugins/terrain-builder.zip", "sha256": "a".repeat(64), "size": 1000,
               "pictures": ["https://trysketchcraft.com/plugins/terrain-1.jpg"], "tags": ["Terrain"]})
    }

    #[test]
    fn an_entry_needs_its_zip_on_the_library_host() {
        assert!(entry(&good()).is_some());
        for url in ["https://evil.example/plugins/x.zip", "http://trysketchcraft.com/plugins/x.zip", "https://trysketchcraft.com/plugins/../x.zip", "https://trysketchcraft.com/plugins/a/x.zip", "https://trysketchcraft.com/plugins/x.exe", "https://trysketchcraft.com.evil.example/plugins/x.zip"] {
            let mut v = good();
            v["url"] = json!(url);
            assert!(entry(&v).is_none(), "{url}");
        }
    }

    #[test]
    fn an_entry_needs_a_fingerprint_size_id_and_version() {
        for (k, bad) in [("sha256", json!("abc")), ("sha256", json!("A".repeat(64))), ("size", json!(0)), ("size", json!(9 << 20)), ("id", json!("Has Space")), ("id", json!("../x")), ("version", json!("one")), ("requires", json!("soon"))] {
            let mut v = good();
            v[k] = bad.clone();
            assert!(entry(&v).is_none(), "{k} {bad}");
        }
    }

    #[test]
    fn an_unknown_tier_counts_as_community_and_off_host_pictures_are_dropped() {
        let mut v = good();
        v["tier"] = json!("verified-by-me");
        v["pictures"] = json!(["https://evil.example/x.jpg", "https://trysketchcraft.com/plugins/ok.png", "https://trysketchcraft.com/plugins/x.svg"]);
        let e = entry(&v).unwrap();
        assert_eq!(e["tier"], "community");
        assert_eq!(e["pictures"], json!(["https://trysketchcraft.com/plugins/ok.png"]));
    }

    #[test]
    fn a_description_keeps_its_length_and_loses_hidden_characters() {
        let mut v = good();
        let long = format!("{}\u{200b}end", "a".repeat(400));
        v["description"] = json!(long);
        let d = entry(&v).unwrap()["description"].as_str().unwrap().to_string();
        assert_eq!(d.chars().count(), 403);
        assert!(d.ends_with("aend"));
        v["description"] = json!("b".repeat(900));
        assert_eq!(entry(&v).unwrap()["description"].as_str().unwrap().len(), 600);
    }

    #[test]
    fn a_zip_may_not_name_hosts_the_entry_does_not() {
        let mut v = good();
        v["hosts"] = json!(["tile.openstreetmap.org"]);
        let e = entry(&v).unwrap();
        assert_eq!(hosts_not_listed(&json!({"network": ["tile.openstreetmap.org"]}), &e), None);
        assert_eq!(hosts_not_listed(&json!({"network": []}), &e), None);
        assert_eq!(hosts_not_listed(&json!({"network": ["tile.openstreetmap.org", "evil.example.com"]}), &e).as_deref(), Some("evil.example.com"));
        // an entry that lists none: any host in the zip is a new one
        assert_eq!(hosts_not_listed(&json!({"network": ["a.example.com"]}), &entry(&good()).unwrap()).as_deref(), Some("a.example.com"));
    }

    #[test]
    fn a_repeated_id_is_kept_once() {
        let idx = json!({"plugins": [good(), good(), {"id": "x"}]});
        let (e, skipped) = parse(idx.to_string().as_bytes()).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(skipped, 2);
    }
}
