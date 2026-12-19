use std::fs;
use std::path::Path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::storage::persistence::addons_file_path;
use crate::storage::secure_vault::{AddonSecretPayload, SecureSecrets};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddonKind { HiResAudio, LyricsProvider, MetadataSource }

impl AddonKind {
    pub const ALL: [AddonKind; 3] = [AddonKind::HiResAudio, AddonKind::LyricsProvider, AddonKind::MetadataSource];
    pub fn label(self) -> &'static str {
        match self { Self::HiResAudio => "Hi-Res / Lossless Audio", Self::LyricsProvider => "Lyrics Provider", Self::MetadataSource => "Metadata / Cover Art" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonMetadata {
    pub id: String, pub name: String, pub version: String, pub kind: AddonKind, pub enabled: bool,
    pub allow_downloads: bool, pub priority: u32, pub last_status: String, pub is_builtin: bool,
    /// Optional symbol hint from the manifest (e.g. "tidal"), drawn in the UI.
    #[serde(default)]
    pub icon: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AddonRegistry { pub addons: Vec<AddonMetadata> }

impl AddonRegistry {
    pub fn load() -> Self { let mut reg = Self::load_from(&addons_file_path()); reg.normalize_priorities(); reg }
    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else { return Self::default_with_lrclib(); };
        let mut reg: Self = serde_json::from_str(&raw).unwrap_or_else(|_| Self::default_with_lrclib());
        reg.normalize_priorities(); reg
    }
    pub fn default_with_lrclib() -> Self {
        Self { addons: vec![AddonMetadata { id: "builtin-lrclib".into(), name: "LRCLIB Synced Lyrics Validator".into(), version: "1.0.0".into(), kind: AddonKind::LyricsProvider, enabled: true, allow_downloads: false, priority: 1, last_status: "Built-in · Online Validator Active".into(), is_builtin: true, icon: String::new() }] }
    }
    pub fn save(&self) -> Result<(), String> { self.save_to(&addons_file_path()) }
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        fs::write(path, serde_json::to_string_pretty(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }
    pub fn normalize_priorities(&mut self) {
        self.addons.sort_by_key(|a| a.priority);
        for (idx, a) in self.addons.iter_mut().enumerate() { a.priority = (idx as u32) + 1; }
    }
    pub fn move_addon_up(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else { return false };
        if pos == 0 { return false; }
        self.addons.swap(pos, pos - 1);
        for (idx, a) in self.addons.iter_mut().enumerate() { a.priority = (idx as u32) + 1; }
        true
    }
    pub fn move_addon_down(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else { return false };
        if pos + 1 >= self.addons.len() { return false; }
        self.addons.swap(pos, pos + 1);
        for (idx, a) in self.addons.iter_mut().enumerate() { a.priority = (idx as u32) + 1; }
        true
    }
    pub fn move_addon_to_top(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else { return false };
        if pos == 0 { return false; }
        let item = self.addons.remove(pos);
        self.addons.insert(0, item);
        for (idx, a) in self.addons.iter_mut().enumerate() { a.priority = (idx as u32) + 1; }
        true
    }
    pub fn set_addon_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(a) = self.addons.iter_mut().find(|a| a.id == id) {
            if a.enabled != enabled { a.enabled = enabled; return true; }
        }
        false
    }
    pub fn any_downloads_enabled(&self) -> bool { self.addons.iter().any(|a| a.enabled && a.allow_downloads) }
    pub fn has_active_audio_addon(&self, legacy_manifest_url: &str, legacy_manifest_json: &str) -> bool {
        if self.addons.iter().any(|a| !a.is_builtin && a.enabled && a.kind == AddonKind::HiResAudio) { return true; }
        !crate::integrations::tidal::tidal_base_url(legacy_manifest_url, legacy_manifest_json).trim().is_empty()
    }
    pub fn ordered_audio_addon_base_urls(&self, vault: &SecureSecrets, legacy_manifest_url: &str, legacy_manifest_json: &str) -> Vec<String> {
        let mut candidates: Vec<&AddonMetadata> = self.addons.iter().filter(|a| !a.is_builtin && a.enabled && a.kind == AddonKind::HiResAudio).collect();
        candidates.sort_by_key(|a| a.priority);
        let mut urls = Vec::new();
        for addon in candidates {
            if let Some(secret) = vault.addon_secrets.get(&addon.id) {
                let base = crate::integrations::tidal::tidal_base_url(&secret.endpoint_url, &secret.manifest_json);
                if !base.trim().is_empty() && !urls.contains(&base) { urls.push(base); }
            }
        }
        let legacy = crate::integrations::tidal::tidal_base_url(legacy_manifest_url, legacy_manifest_json);
        if !legacy.trim().is_empty() && !urls.contains(&legacy) { urls.push(legacy); }
        urls
    }
    pub fn effective_audio_addon_base_url(&self, vault: &SecureSecrets, legacy_manifest_url: &str, legacy_manifest_json: &str) -> String {
        self.ordered_audio_addon_base_urls(vault, legacy_manifest_url, legacy_manifest_json).into_iter().next().unwrap_or_default()
    }
    pub fn install_from_manifest_json(&mut self, vault: &mut SecureSecrets, raw_json: &str, override_url: Option<&str>, api_key: &str) -> Result<String, String> {
        let val: Value = serde_json::from_str(raw_json).map_err(|e| format!("Invalid Add-on manifest JSON: {e}"))?;
        let name = val.get("name").and_then(|v| v.as_str()).unwrap_or("Loaded Audio Add-on").trim().to_string();
        let version = val.get("version").and_then(|v| v.as_str()).unwrap_or("1.0.0").to_string();
        let id = val.get("id").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| {
            format!("addon-{}-{}", self.addons.len() + 1, name.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect::<String>().to_lowercase())
        });
        let endpoint_url = override_url.filter(|u| !u.trim().is_empty()).or_else(|| val.get("url").and_then(|v| v.as_str())).or_else(|| val.get("endpoint").and_then(|v| v.as_str())).ok_or("Manifest JSON is missing a valid `url` or `endpoint` field.")?.trim().to_string();
        let allow_downloads = match val.get("allowDownloads") { Some(Value::Bool(b)) => *b, Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0, _ => false };
        let kind = if val.get("resources").and_then(|r| r.as_array()).map(|arr| arr.iter().any(|x| x.as_str() == Some("lyrics"))) == Some(true) { AddonKind::LyricsProvider } else { AddonKind::HiResAudio };
        vault.addon_secrets.insert(id.clone(), AddonSecretPayload { endpoint_url, api_key: api_key.trim().to_string(), manifest_json: raw_json.to_string() });
        let existing_priority = self.addons.iter().find(|a| a.id == id).map(|a| a.priority).unwrap_or(1);
        let meta = AddonMetadata { id: id.clone(), name: name.clone(), version, kind, enabled: true, allow_downloads, priority: existing_priority, last_status: "Loaded · Stored in Encrypted Vault".into(), is_builtin: false, icon: val.get("icon").and_then(|v| v.as_str()).unwrap_or("").trim().to_string() };
        if let Some(existing) = self.addons.iter_mut().find(|a| a.id == id) { *existing = meta; } else { self.addons.insert(0, meta); }
        self.normalize_priorities();
        Ok(name)
    }
    pub fn install_from_manifest_url(&mut self, vault: &mut SecureSecrets, manifest_url: &str, api_key: &str) -> Result<String, String> {
        let trimmed = manifest_url.trim();
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") { return Err("Manifest URL must start with https:// or http://".into()); }
        let mut req = ureq::get(trimmed).set("User-Agent", "ReChord-PC/1.0.8");
        if !api_key.trim().is_empty() { req = req.set("Authorization", &format!("Bearer {}", api_key.trim())); }
        let raw_json = req.call().map_err(|e| format!("Failed to fetch add-on manifest: {e}"))?.into_string().map_err(|e| format!("Failed to read add-on manifest body: {e}"))?;
        self.install_from_manifest_json(vault, &raw_json, Some(trimmed), api_key)
    }
    pub fn remove_addon(&mut self, id: &str, vault: &mut SecureSecrets) { self.addons.retain(|a| a.id != id || a.is_builtin); vault.addon_secrets.remove(id); self.normalize_priorities(); }
    pub fn test_addon_connection(addon: &AddonMetadata, vault: &SecureSecrets) -> String {
        if addon.is_builtin {
            return match ureq::get("https://lrclib.net/api/search?q=test").timeout(std::time::Duration::from_secs(3)).call() { Ok(r) => format!("Online (HTTP {})", r.status()), Err(_) => "Offline (Using Local Cache)".into() };
        }
        let Some(secret) = vault.addon_secrets.get(&addon.id) else { return "Vault entry missing — reload add-on".into(); };
        let test_url = secret.endpoint_url.replace("{title}", "test").replace("{artist}", "test").replace("{album}", "test").replace("{id}", "test");
        let mut req = ureq::get(&test_url).timeout(std::time::Duration::from_secs(4)).set("User-Agent", "ReChord-PC/1.0.8");
        if !secret.api_key.is_empty() { req = req.set("Authorization", &format!("Bearer {}", secret.api_key)); }
        match req.call() { Ok(resp) => format!("Online (HTTP {})", resp.status()), Err(ureq::Error::Status(code, _)) => format!("Reachable (HTTP {code})"), Err(e) => format!("Unreachable ({e})") }
    }
    pub fn resolve_hires_stream(&self, vault: &SecureSecrets, title: &str, artist: &str, album: &str, video_id: &str) -> Option<(String, String)> {
        let mut candidates: Vec<&AddonMetadata> = self.addons.iter().filter(|a| a.enabled && a.kind == AddonKind::HiResAudio).collect();
        candidates.sort_by_key(|a| a.priority);
        for addon in candidates {
            let Some(secret) = vault.addon_secrets.get(&addon.id) else { continue; };
            let base = crate::integrations::tidal::tidal_base_url(&secret.endpoint_url, &secret.manifest_json);
            if !base.is_empty() {
                if let Ok((_item, dl)) = crate::integrations::tidal::tidal_find_and_download_exact(&base, title, artist, album, 0.0, &crate::storage::persistence::data_root_dir().join("cache")) {
                    return Some((addon.name.clone(), dl.path.to_string_lossy().to_string()));
                }
            }
            let url = secret.endpoint_url.replace("{title}", &url_encode_simple(title)).replace("{artist}", &url_encode_simple(artist)).replace("{album}", &url_encode_simple(album)).replace("{id}", &url_encode_simple(video_id));
            let mut req = ureq::get(&url).timeout(std::time::Duration::from_secs(5)).set("User-Agent", "ReChord-PC/1.0.8");
            if !secret.api_key.is_empty() { req = req.set("Authorization", &format!("Bearer {}", secret.api_key)); }
            if let Ok(resp) = req.call() {
                if let Ok(val) = resp.into_json::<Value>() {
                    for key in ["streamUrl", "stream_url", "url", "audioUrl"] {
                        if let Some(u) = val.get(key).and_then(|v| v.as_str()) { if u.starts_with("http") { return Some((addon.name.clone(), u.to_string())); } }
                    }
                }
            }
        }
        None
    }
}

pub fn url_encode_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b { b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char), b' ' => out.push_str("%20"), _ => out.push_str(&format!("%{:02X}", b)) }
    }
    out
}
