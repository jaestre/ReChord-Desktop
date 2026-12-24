use std::collections::HashSet;
use std::fs;
use std::path::Path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use crate::storage::persistence::addons_file_path;
use crate::storage::secure_vault::{AddonSecretPayload, SecureSecrets};

pub const MAX_BULK_ADDON_URLS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AccountProvider {
    Qobuz,
    Tidal,
    Deezer,
}

impl AccountProvider {
    pub const ALL: [Self; 3] = [Self::Qobuz, Self::Tidal, Self::Deezer];

    pub fn addon_id(self) -> &'static str {
        match self {
            Self::Qobuz => "builtin-qobuz",
            Self::Tidal => "builtin-tidal",
            Self::Deezer => "builtin-deezer",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Qobuz => "Qobuz Hi-Res",
            Self::Tidal => "TIDAL HiFi / Max",
            Self::Deezer => "Deezer HiFi",
        }
    }

    pub fn icon_hint(self) -> &'static str {
        match self {
            Self::Qobuz => "qobuz",
            Self::Tidal => "tidal",
            Self::Deezer => "deezer",
        }
    }

    pub fn is_signed_in(self, vault: &SecureSecrets) -> bool {
        match self {
            Self::Qobuz => vault.has_qobuz(),
            Self::Tidal => vault.has_tidal(),
            Self::Deezer => vault.has_deezer(),
        }
    }

    pub fn account_summary(self, vault: &SecureSecrets) -> String {
        match self {
            Self::Qobuz => {
                let n = if vault.qobuz_display_name.is_empty() { "Qobuz" } else { vault.qobuz_display_name.as_str() };
                let s = if vault.qobuz_subscription.is_empty() { "Hi-Res FLAC" } else { vault.qobuz_subscription.as_str() };
                format!("Signed in · {n} ({s})")
            }
            Self::Tidal => {
                let l = if vault.tidal_user_label.is_empty() { "TIDAL PKCE" } else { vault.tidal_user_label.as_str() };
                format!("Signed in · {l}")
            }
            Self::Deezer => {
                let n = if vault.deezer_user_label.is_empty() { "Deezer" } else { vault.deezer_user_label.as_str() };
                let t = if vault.deezer_tier.is_empty() { "HiFi" } else { vault.deezer_tier.as_str() };
                format!("Signed in · {n} ({t})")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AddonKind { HiResAudio, LyricsProvider, MetadataSource }

impl AddonKind {
    pub const ALL: [AddonKind; 3] = [AddonKind::HiResAudio, AddonKind::LyricsProvider, AddonKind::MetadataSource];
    pub fn label(self) -> &'static str {
        match self {
            Self::HiResAudio => "Hi-Res / Lossless Audio",
            Self::LyricsProvider => "Lyrics Provider",
            Self::MetadataSource => "Metadata / Cover Art",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonMetadata {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: AddonKind,
    pub enabled: bool,
    pub allow_downloads: bool,
    pub priority: u32,
    pub last_status: String,
    pub is_builtin: bool,
    /// Optional symbol hint from the manifest (e.g. "tidal"), drawn in the UI.
    #[serde(default)]
    pub icon: String,
    /// Built-in account-backed streaming add-on (Qobuz, TIDAL PKCE, Deezer), matching Android SourcesScreen.
    #[serde(default)]
    pub account_provider: Option<AccountProvider>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BulkAddonImportReport {
    pub added_names: Vec<String>,
    pub skipped_duplicates: usize,
    pub failures: Vec<String>,
}

impl BulkAddonImportReport {
    pub fn summary_line(&self) -> String {
        format!(
            "Added {} · Skipped {} duplicates · {} failed",
            self.added_names.len(),
            self.skipped_duplicates,
            self.failures.len()
        )
    }
}

/// Strips query parameters, trailing slashes, and `/manifest.json` so equivalent
/// root and manifest URLs compare equal (1:1 with Android `AddonClient.normalizeBase`).
pub fn normalize_addon_base_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let no_query = trimmed.split('?').next().unwrap_or(trimmed).trim_end_matches('/');
    let base = if no_query.len() >= 14
        && no_query[no_query.len() - 14..].eq_ignore_ascii_case("/manifest.json")
    {
        &no_query[..no_query.len() - 14]
    } else {
        no_query
    };
    base.trim_end_matches('/').to_string()
}

fn parse_allow_downloads_flag(val: Option<&Value>, default_if_absent: bool) -> bool {
    match val {
        None | Some(Value::Null) => default_if_absent,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(i64::from(default_if_absent)) != 0,
        Some(Value::String(s)) => {
            let t = s.trim();
            !t.eq_ignore_ascii_case("false") && t != "0" && !t.eq_ignore_ascii_case("no")
        }
        _ => default_if_absent,
    }
}

fn extract_host_label(url: &str) -> String {
    let after_scheme = url.split("://").nth(1).unwrap_or(url);
    after_scheme
        .split('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Addon Server")
        .to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AddonRegistry {
    pub addons: Vec<AddonMetadata>,
}

impl AddonRegistry {
    pub fn load() -> Self {
        let mut reg = Self::load_from(&addons_file_path());
        reg.normalize_priorities();
        reg
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default_with_lrclib();
        };
        let mut reg: Self =
            serde_json::from_str(&raw).unwrap_or_else(|_| Self::default_with_lrclib());
        reg.normalize_priorities();
        reg
    }

    pub fn default_with_lrclib() -> Self {
        Self {
            addons: vec![AddonMetadata {
                id: "builtin-lrclib".into(),
                name: "LRCLIB Synced Lyrics Validator".into(),
                version: "1.0.0".into(),
                kind: AddonKind::LyricsProvider,
                enabled: true,
                allow_downloads: false,
                priority: 1,
                last_status: "Built-in · Online Validator Active".into(),
                is_builtin: true,
                icon: String::new(),
                account_provider: None,
            }],
        }
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&addons_file_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(
            path,
            serde_json::to_string_pretty(self).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())
    }

    pub fn normalize_priorities(&mut self) {
        self.addons.sort_by_key(|a| a.priority);
        for (idx, a) in self.addons.iter_mut().enumerate() {
            a.priority = (idx as u32) + 1;
        }
    }

    pub fn move_addon_up(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        self.addons.swap(pos, pos - 1);
        for (idx, a) in self.addons.iter_mut().enumerate() {
            a.priority = (idx as u32) + 1;
        }
        true
    }

    pub fn move_addon_down(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos + 1 >= self.addons.len() {
            return false;
        }
        self.addons.swap(pos, pos + 1);
        for (idx, a) in self.addons.iter_mut().enumerate() {
            a.priority = (idx as u32) + 1;
        }
        true
    }

    pub fn move_addon_to_top(&mut self, id: &str) -> bool {
        self.normalize_priorities();
        let Some(pos) = self.addons.iter().position(|a| a.id == id) else {
            return false;
        };
        if pos == 0 {
            return false;
        }
        let item = self.addons.remove(pos);
        self.addons.insert(0, item);
        for (idx, a) in self.addons.iter_mut().enumerate() {
            a.priority = (idx as u32) + 1;
        }
        true
    }

    pub fn set_addon_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(a) = self.addons.iter_mut().find(|a| a.id == id) {
            if a.enabled != enabled {
                a.enabled = enabled;
                return true;
            }
        }
        false
    }

    /// Android `SourceRegistry.kt` parity: ensures Qobuz, TIDAL (PKCE), and Deezer
    /// exist as built-in Hi-Res Audio add-on entries inside `Sources & Add-ons`.
    /// Each starts OFF (`enabled: false`) until the user signs in, keeping downloads
    /// disabled by default until signed in or an external download add-on is loaded.
    pub fn ensure_builtin_streaming_addons(&mut self, vault: &SecureSecrets) {
        let mut inserted = false;
        for (idx, prov) in AccountProvider::ALL.iter().copied().enumerate() {
            let id = prov.addon_id();
            if let Some(existing) = self.addons.iter_mut().find(|a| a.id == id) {
                existing.account_provider = Some(prov);
                existing.is_builtin = true;
                existing.allow_downloads = true;
                existing.kind = AddonKind::HiResAudio;
                if existing.icon.is_empty() {
                    existing.icon = prov.icon_hint().into();
                }
            } else {
                let signed = prov.is_signed_in(vault);
                let meta = AddonMetadata {
                    id: id.into(),
                    name: prov.display_name().into(),
                    version: "1.18".into(),
                    kind: AddonKind::HiResAudio,
                    enabled: signed,
                    allow_downloads: true,
                    priority: (idx as u32) + 1,
                    last_status: if signed {
                        prov.account_summary(vault)
                    } else {
                        "Sign in to enable streaming & FLAC downloads".into()
                    },
                    is_builtin: true,
                    icon: prov.icon_hint().into(),
                    account_provider: Some(prov),
                };
                self.addons.insert(idx.min(self.addons.len()), meta);
                inserted = true;
            }
        }
        self.sync_account_states(vault);
        if inserted {
            self.normalize_priorities();
        }
    }

    /// Keeps built-in account add-ons strictly synchronized with DPAPI vault credentials.
    pub fn sync_account_states(&mut self, vault: &SecureSecrets) {
        for addon in &mut self.addons {
            if let Some(prov) = addon.account_provider {
                if prov.is_signed_in(vault) {
                    addon.last_status = prov.account_summary(vault);
                } else {
                    addon.enabled = false;
                    addon.last_status = "Sign in to enable streaming & FLAC downloads".into();
                }
            }
        }
    }

    /// Mirrors Android `SourceRegistry.onQobuzAuthChanged(signedIn)`: auto-enables the
    /// built-in add-on when sign-in succeeds (unlocking streaming + FLAC downloads) and
    /// turns it OFF on sign-out.
    pub fn on_account_auth_changed(&mut self, provider: AccountProvider, signed_in: bool, vault: &SecureSecrets) {
        self.ensure_builtin_streaming_addons(vault);
        if let Some(addon) = self.addons.iter_mut().find(|a| a.account_provider == Some(provider)) {
            addon.enabled = signed_in && provider.is_signed_in(vault);
            addon.last_status = if addon.enabled {
                provider.account_summary(vault)
            } else {
                "Sign in to enable streaming & FLAC downloads".into()
            };
        }
        let _ = self.save();
    }

    pub fn is_account_addon_active(&self, provider: AccountProvider, vault: &SecureSecrets) -> bool {
        provider.is_signed_in(vault)
            && self
                .addons
                .iter()
                .any(|a| a.account_provider == Some(provider) && a.enabled)
    }

    pub fn any_downloads_enabled(&self) -> bool {
        self.addons.iter().any(|a| a.enabled && a.allow_downloads)
    }

    pub fn any_downloads_enabled_for_vault(&self, vault: &SecureSecrets) -> bool {
        self.addons.iter().any(|a| {
            if !a.enabled || !a.allow_downloads {
                return false;
            }
            match a.account_provider {
                Some(prov) => prov.is_signed_in(vault),
                None => true,
            }
        })
    }

    pub fn has_active_audio_addon(
        &self,
        legacy_manifest_url: &str,
        legacy_manifest_json: &str,
    ) -> bool {
        if self.addons.iter().any(|a| {
            a.enabled
                && a.kind == AddonKind::HiResAudio
                && (!a.is_builtin || a.account_provider.is_some())
        }) {
            return true;
        }
        !crate::integrations::streaming::tidal_base_url(legacy_manifest_url, legacy_manifest_json)
            .trim()
            .is_empty()
    }

    pub fn ordered_audio_addon_base_urls(
        &self,
        vault: &SecureSecrets,
        legacy_manifest_url: &str,
        legacy_manifest_json: &str,
    ) -> Vec<String> {
        let mut candidates: Vec<&AddonMetadata> = self
            .addons
            .iter()
            .filter(|a| !a.is_builtin && a.enabled && a.kind == AddonKind::HiResAudio)
            .collect();
        candidates.sort_by_key(|a| a.priority);
        let mut urls = Vec::new();
        for addon in candidates {
            if let Some(secret) = vault.addon_secrets.get(&addon.id) {
                let mut base = crate::integrations::streaming::tidal_base_url(
                    &secret.endpoint_url,
                    &secret.manifest_json,
                );
                if base.trim().is_empty() {
                    base = normalize_addon_base_url(&secret.endpoint_url);
                }
                if !base.trim().is_empty()
                    && !urls.iter().any(|u: &String| u.eq_ignore_ascii_case(&base))
                {
                    urls.push(base);
                }
            }
        }
        let legacy =
            crate::integrations::streaming::tidal_base_url(legacy_manifest_url, legacy_manifest_json);
        if !legacy.trim().is_empty()
            && !urls.iter().any(|u: &String| u.eq_ignore_ascii_case(&legacy))
        {
            urls.push(legacy);
        }
        urls
    }

    pub fn effective_audio_addon_base_url(
        &self,
        vault: &SecureSecrets,
        legacy_manifest_url: &str,
        legacy_manifest_json: &str,
    ) -> String {
        self.ordered_audio_addon_base_urls(vault, legacy_manifest_url, legacy_manifest_json)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    /// Checks whether an add-on with the same ID or normalized base URL already exists.
    pub fn has_duplicate_addon(
        &self,
        vault: &SecureSecrets,
        candidate_id: Option<&str>,
        base_url: &str,
    ) -> bool {
        if let Some(cid) = candidate_id.filter(|s| !s.trim().is_empty()) {
            if self
                .addons
                .iter()
                .any(|a| !a.is_builtin && a.id.eq_ignore_ascii_case(cid))
            {
                return true;
            }
        }
        let norm = normalize_addon_base_url(base_url);
        if norm.is_empty() {
            return false;
        }
        self.addons.iter().filter(|a| !a.is_builtin).any(|a| {
            vault.addon_secrets.get(&a.id).map_or(false, |sec| {
                let existing_base = normalize_addon_base_url(&sec.endpoint_url);
                let existing_tidal = crate::integrations::streaming::tidal_base_url(
                    &sec.endpoint_url,
                    &sec.manifest_json,
                );
                existing_base.eq_ignore_ascii_case(&norm)
                    || normalize_addon_base_url(&existing_tidal).eq_ignore_ascii_case(&norm)
            })
        })
    }

    /// Single-manifest install (inserts new single add-ons at Priority #1 for backward compatibility).
    pub fn install_from_manifest_json(
        &mut self,
        vault: &mut SecureSecrets,
        raw_json: &str,
        override_url: Option<&str>,
        api_key: &str,
    ) -> Result<String, String> {
        let val: Value = serde_json::from_str(raw_json)
            .map_err(|e| format!("Invalid Add-on manifest JSON: {e}"))?;
        let name = val
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Loaded Audio Add-on")
            .trim()
            .to_string();
        let version = val
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0.0")
            .to_string();
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "addon-{}-{}",
                    self.addons.len() + 1,
                    name.chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .take(12)
                        .collect::<String>()
                        .to_lowercase()
                )
            });
        let endpoint_url = override_url
            .filter(|u| !u.trim().is_empty())
            .or_else(|| val.get("url").and_then(|v| v.as_str()))
            .or_else(|| val.get("endpoint").and_then(|v| v.as_str()))
            .or_else(|| val.get("baseUrl").and_then(|v| v.as_str()))
            .ok_or("Manifest JSON is missing a valid `url` or `endpoint` field.")?
            .trim()
            .to_string();
        let allow_downloads = parse_allow_downloads_flag(val.get("allowDownloads"), true);
        let kind = if val
            .get("resources")
            .and_then(|r| r.as_array())
            .map(|arr| {
                arr.iter().any(|x| x.as_str() == Some("lyrics"))
                    && !arr
                        .iter()
                        .any(|x| matches!(x.as_str(), Some("search") | Some("stream")))
            })
            == Some(true)
        {
            AddonKind::LyricsProvider
        } else {
            AddonKind::HiResAudio
        };
        vault.addon_secrets.insert(
            id.clone(),
            AddonSecretPayload {
                endpoint_url,
                api_key: api_key.trim().to_string(),
                manifest_json: raw_json.to_string(),
            },
        );
        let existing_priority = self
            .addons
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.priority)
            .unwrap_or(1);
        let meta = AddonMetadata {
            id: id.clone(),
            name: name.clone(),
            version,
            kind,
            enabled: true,
            allow_downloads,
            priority: existing_priority,
            last_status: "Loaded · Stored in Encrypted Vault".into(),
            is_builtin: false,
            icon: val
                .get("icon")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string(),
            account_provider: None,
        };
        if let Some(existing) = self.addons.iter_mut().find(|a| a.id == id) {
            *existing = meta;
        } else {
            for a in &mut self.addons {
                a.priority = a.priority.saturating_add(1);
            }
            self.addons.insert(0, meta);
        }
        self.normalize_priorities();
        Ok(name)
    }

    pub fn install_from_manifest_url(
        &mut self,
        vault: &mut SecureSecrets,
        manifest_url: &str,
        api_key: &str,
    ) -> Result<String, String> {
        let rep = self.identify_and_install_url(vault, manifest_url, api_key)?;
        if let Some(first) = rep.added_names.into_iter().next() {
            Ok(first)
        } else if rep.skipped_duplicates > 0 {
            Err("That add-on is already installed.".into())
        } else {
            Err(rep
                .failures
                .into_iter()
                .next()
                .unwrap_or_else(|| "Could not load add-on.".into()))
        }
    }

    /// Appends one manifest object in batch order (ahead of built-in LRCLIB) for bulk imports.
    fn append_manifest_object_in_order(
        &mut self,
        vault: &mut SecureSecrets,
        obj: &serde_json::Map<String, Value>,
        raw_item_json: &str,
        fallback_url: Option<&str>,
        api_key: &str,
    ) -> Result<Option<String>, String> {
        if obj.keys().any(|k| k.starts_with("category:")) {
            return Err("JavaScript module index detected — ReChord Desktop uses HTTP JSON add-ons.".into());
        }
        let explicit_id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let endpoint_raw = obj
            .get("url")
            .and_then(|v| v.as_str())
            .or_else(|| obj.get("endpoint").and_then(|v| v.as_str()))
            .or_else(|| obj.get("baseUrl").and_then(|v| v.as_str()))
            .or(fallback_url)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Manifest entry is missing `url` / `baseUrl`.".to_string())?;

        let norm_base = normalize_addon_base_url(endpoint_raw);
        if self.has_duplicate_addon(vault, explicit_id, &norm_base) {
            return Ok(None);
        }

        let resources: Vec<String> = obj
            .get("resources")
            .and_then(|r| r.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_ascii_lowercase()))
                    .collect()
            })
            .unwrap_or_default();

        let has_lyrics = resources.iter().any(|r| r == "lyrics");
        let has_audio = resources.is_empty()
            || resources
                .iter()
                .any(|r| r == "search" || r == "stream" || r == "audio");
        if !resources.is_empty() && !has_lyrics && !has_audio {
            return Err(format!(
                "Add-on declares [{}] — ReChord needs `search` or `lyrics`.",
                resources.join(", ")
            ));
        }
        let kind = if has_lyrics && !resources.iter().any(|r| r == "search" || r == "stream") {
            AddonKind::LyricsProvider
        } else {
            AddonKind::HiResAudio
        };

        let name = obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| explicit_id.map(str::to_string))
            .unwrap_or_else(|| extract_host_label(&norm_base));
        let version = obj
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0.0")
            .trim()
            .to_string();
        let slug: String = norm_base
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(24)
            .collect::<String>()
            .to_lowercase();
        let id = explicit_id
            .map(str::to_string)
            .unwrap_or_else(|| format!("addon-{slug}-{}", self.addons.len() + 1));

        let allow_downloads = parse_allow_downloads_flag(obj.get("allowDownloads"), true);
        let icon = obj
            .get("icon")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        vault.addon_secrets.insert(
            id.clone(),
            AddonSecretPayload {
                endpoint_url: endpoint_raw.to_string(),
                api_key: api_key.trim().to_string(),
                manifest_json: raw_item_json.to_string(),
            },
        );

        let insert_idx = self
            .addons
            .iter()
            .position(|a| a.is_builtin)
            .unwrap_or(self.addons.len());
        for a in self.addons.iter_mut().skip(insert_idx) {
            a.priority = a.priority.saturating_add(1);
        }
        self.addons.insert(
            insert_idx,
            AddonMetadata {
                id,
                name: name.clone(),
                version,
                kind,
                enabled: true,
                allow_downloads,
                priority: (insert_idx as u32) + 1,
                last_status: "Loaded · Stored in Encrypted Vault".into(),
                is_builtin: false,
                icon,
                account_provider: None,
            },
        );
        self.normalize_priorities();
        Ok(Some(name))
    }

    /// Parses and installs 1..N add-ons from a single manifest JSON, a JSON array `[...]`,
    /// or a multi-addon bundle `{ "addons" | "sources" | "manifests": [...] }`.
    pub fn install_bulk_manifest_json(
        &mut self,
        vault: &mut SecureSecrets,
        raw_json: &str,
        fallback_url: Option<&str>,
        api_key: &str,
    ) -> Result<BulkAddonImportReport, String> {
        let root: Value = serde_json::from_str(raw_json)
            .map_err(|e| format!("Invalid Add-on JSON: {e}"))?;
        let mut report = BulkAddonImportReport::default();

        let items: Vec<Value> = match root {
            Value::Array(arr) => arr,
            Value::Object(ref map) => {
                if let Some(arr) = map
                    .get("addons")
                    .or_else(|| map.get("sources"))
                    .or_else(|| map.get("manifests"))
                    .and_then(|v| v.as_array())
                {
                    arr.clone()
                } else {
                    let looks_like_manifest = map.get("resources").and_then(|v| v.as_array()).is_some()
                        || map.contains_key("url")
                        || map.contains_key("endpoint")
                        || map.contains_key("baseUrl")
                        || (map.contains_key("id")
                            && (map.contains_key("name") || map.contains_key("version")));
                    if !looks_like_manifest {
                        return Err("JSON object is not a recognized add-on manifest or bundle.".into());
                    }
                    vec![root]
                }
            }
            _ => return Err("Add-on JSON must be an object or array of manifests.".into()),
        };

        if items.is_empty() {
            return Err("Add-on JSON bundle contains zero entries.".into());
        }

        let single_fallback = if items.len() == 1 { fallback_url } else { None };
        for (idx, item) in items.iter().enumerate() {
            let Some(obj) = item.as_object() else {
                report
                    .failures
                    .push(format!("Entry {}: not a JSON object", idx + 1));
                continue;
            };
            let raw_one = serde_json::to_string(item).unwrap_or_default();
            match self.append_manifest_object_in_order(vault, obj, &raw_one, single_fallback, api_key)
            {
                Ok(Some(name)) => report.added_names.push(name),
                Ok(None) => report.skipped_duplicates += 1,
                Err(e) => report.failures.push(format!("Entry {}: {e}", idx + 1)),
            }
        }
        Ok(report)
    }

    /// 3-pass endpoint detection matching Android's `SourceFormats.identify`:
    /// 1. Direct `.json` link or `{base}/manifest.json`
    /// 2. Bare root `{url}`
    /// 3. Manifest-less `{base}/search?q=love` probe -> synthesizes a working manifest!
    pub fn identify_and_install_url(
        &mut self,
        vault: &mut SecureSecrets,
        raw_url: &str,
        api_key: &str,
    ) -> Result<BulkAddonImportReport, String> {
        let url = raw_url.trim().trim_end_matches('/');
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err("Address must start with https:// or http://".into());
        }
        let base = normalize_addon_base_url(url);
        if self.has_duplicate_addon(vault, None, &base) {
            return Ok(BulkAddonImportReport {
                added_names: Vec::new(),
                skipped_duplicates: 1,
                failures: Vec::new(),
            });
        }

        let is_doc = url
            .split('?')
            .next()
            .unwrap_or(url)
            .to_ascii_lowercase()
            .ends_with(".json");
        let manifest_url = format!("{base}/manifest.json");
        let attempts = if is_doc {
            vec![url.to_string(), manifest_url]
        } else {
            vec![manifest_url, url.to_string()]
        };

        let fetch_str = |target: &str| -> Result<String, String> {
            let mut req = ureq::get(target)
                .timeout(std::time::Duration::from_secs(6))
                .set("User-Agent", "ReChord-PC/1.12");
            if !api_key.trim().is_empty() {
                req = req.set("Authorization", &format!("Bearer {}", api_key.trim()));
            }
            req.call()
                .map_err(|e| e.to_string())?
                .into_string()
                .map_err(|e| e.to_string())
        };

        let mut last_err = String::new();
        for attempt in &attempts {
            match fetch_str(attempt) {
                Ok(body) => match self.install_bulk_manifest_json(vault, &body, Some(&base), api_key)
                {
                    Ok(rep) if !rep.added_names.is_empty() || rep.skipped_duplicates > 0 => {
                        return Ok(rep);
                    }
                    Ok(rep) if !rep.failures.is_empty() => last_err = rep.failures.join("; "),
                    Ok(_) => {}
                    Err(e) => last_err = e,
                },
                Err(e) => last_err = e,
            }
        }

        // Pass 3: Manifest-less `/search?q=love` probe
        let probe_url = format!("{base}/search?q=love");
        if let Ok(body) = fetch_str(&probe_url) {
            if let Ok(val) = serde_json::from_str::<Value>(&body) {
                let looks_like_search = val.is_array()
                    || val.get("tracks").and_then(|v| v.as_array()).is_some()
                    || val.get("items").and_then(|v| v.as_array()).is_some()
                    || val.get("results").and_then(|v| v.as_array()).is_some()
                    || val.get("data").is_some();
                if looks_like_search {
                    let host_name = extract_host_label(&base);
                    let synth = serde_json::json!({
                        "name": host_name,
                        "version": "1.0.0",
                        "resources": ["search", "stream"],
                        "url": base,
                        "allowDownloads": true
                    });
                    return self.install_bulk_manifest_json(
                        vault,
                        &synth.to_string(),
                        Some(&base),
                        api_key,
                    );
                }
            }
        }

        Err(if last_err.is_empty() {
            "Nothing answered with an add-on manifest or /search endpoint".into()
        } else {
            last_err
        })
    }

    /// Bulk multi-URL importer (1:1 with ReChord Android `BulkSourceImportDialog`):
    /// - One URL per line, ignores blank lines and `#` comments.
    /// - Maximum 50 URLs per batch, skips duplicates, preserves exact paste order.
    pub fn install_bulk_urls(
        &mut self,
        vault: &mut SecureSecrets,
        raw_lines: &str,
        api_key: &str,
    ) -> BulkAddonImportReport {
        let entries: Vec<&str> = raw_lines
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();

        let mut report = BulkAddonImportReport::default();
        if entries.len() > MAX_BULK_ADDON_URLS {
            report.failures.push(format!(
                "Please import no more than {MAX_BULK_ADDON_URLS} URLs at a time (pasted {}).",
                entries.len()
            ));
            return report;
        }

        let mut seen_bases = HashSet::new();
        for (idx, line_url) in entries.iter().enumerate() {
            let norm_key = normalize_addon_base_url(line_url).to_ascii_lowercase();
            if !norm_key.is_empty() && !seen_bases.insert(norm_key) {
                report.skipped_duplicates += 1;
                continue;
            }
            match self.identify_and_install_url(vault, line_url, api_key) {
                Ok(sub) => {
                    report.added_names.extend(sub.added_names);
                    report.skipped_duplicates += sub.skipped_duplicates;
                    for f in sub.failures {
                        report.failures.push(format!("Line {}: {f}", idx + 1));
                    }
                }
                Err(e) => report.failures.push(format!("Line {}: {e}", idx + 1)),
            }
        }
        report
    }

    /// Interactive search across ALL enabled audio add-ons in priority order (deduplicating results).
    pub fn search_interactive_all_addons(
        &self,
        vault: &SecureSecrets,
        legacy_manifest_url: &str,
        legacy_manifest_json: &str,
        query: &str,
    ) -> Result<Vec<crate::integrations::streaming::TidalSearchItem>, String> {
        let bases =
            self.ordered_audio_addon_base_urls(vault, legacy_manifest_url, legacy_manifest_json);
        if bases.is_empty() {
            return Err("There are no add-ons loaded. Please load an add-on file".into());
        }
        let mut combined = Vec::new();
        let mut seen_sigs = HashSet::new();
        let mut last_err = None;
        let mut any_ok = false;

        for base in bases {
            match crate::integrations::streaming::tidal_search_interactive(&base, query) {
                Ok(items) => {
                    any_ok = true;
                    for it in items {
                        let sig = format!(
                            "{}|{}|{}",
                            it.title.to_lowercase(),
                            it.artist.to_lowercase(),
                            it.opaque_id
                        );
                        if seen_sigs.insert(sig) {
                            combined.push(it);
                        }
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }
        if !combined.is_empty() || any_ok {
            Ok(combined)
        } else {
            Err(last_err.unwrap_or_else(|| "All configured add-ons were unreachable.".into()))
        }
    }

    pub fn remove_addon(&mut self, id: &str, vault: &mut SecureSecrets) {
        self.addons.retain(|a| a.id != id || a.is_builtin);
        vault.addon_secrets.remove(id);
        self.normalize_priorities();
    }

    pub fn test_addon_connection(addon: &AddonMetadata, vault: &SecureSecrets) -> String {
        if let Some(prov) = addon.account_provider {
            if !prov.is_signed_in(vault) {
                return "Not signed in — click Sign in to connect".into();
            }
            return match prov {
                AccountProvider::Qobuz => match crate::integrations::qobuz::verify_user_auth_token(
                    &vault.qobuz_user_auth_token,
                    &vault.qobuz_app_id,
                    &vault.qobuz_app_secret,
                ) {
                    Ok(s) => format!("Online · {} ({})", s.display_name, s.subscription_label),
                    Err(e) => format!("Session check failed: {e}"),
                },
                AccountProvider::Tidal => match crate::integrations::streaming::tidal_verify_access_token(&vault.tidal_access_token) {
                    Ok(s) => format!("Online · {}", s.user_label),
                    Err(e) => format!("Session check failed: {e}"),
                },
                AccountProvider::Deezer => match crate::integrations::deezer::verify_deezer_arl(&vault.deezer_arl) {
                    Ok(s) => format!("Online · {} ({})", s.display_name, s.tier_label),
                    Err(e) => format!("Session check failed: {e}"),
                },
            };
        }
        if addon.is_builtin {
            return match ureq::get("https://lrclib.net/api/search?q=test")
                .timeout(std::time::Duration::from_secs(3))
                .call()
            {
                Ok(r) => format!("Online (HTTP {})", r.status()),
                Err(_) => "Offline (Using Local Cache)".into(),
            };
        }
        let Some(secret) = vault.addon_secrets.get(&addon.id) else {
            return "Vault entry missing — reload add-on".into();
        };
        let test_url = secret
            .endpoint_url
            .replace("{title}", "test")
            .replace("{artist}", "test")
            .replace("{album}", "test")
            .replace("{id}", "test");
        let mut req = ureq::get(&test_url)
            .timeout(std::time::Duration::from_secs(4))
            .set("User-Agent", "ReChord-PC/1.12");
        if !secret.api_key.is_empty() {
            req = req.set("Authorization", &format!("Bearer {}", secret.api_key));
        }
        match req.call() {
            Ok(resp) => format!("Online (HTTP {})", resp.status()),
            Err(ureq::Error::Status(code, _)) => format!("Reachable (HTTP {code})"),
            Err(e) => format!("Unreachable ({e})"),
        }
    }

    pub fn resolve_hires_stream(
        &self,
        vault: &SecureSecrets,
        title: &str,
        artist: &str,
        album: &str,
        video_id: &str,
    ) -> Option<(String, String)> {
        let mut candidates: Vec<&AddonMetadata> = self
            .addons
            .iter()
            .filter(|a| a.enabled && a.kind == AddonKind::HiResAudio)
            .collect();
        candidates.sort_by_key(|a| a.priority);
        for addon in candidates {
            if let Some(prov) = addon.account_provider {
                if !prov.is_signed_in(vault) {
                    continue;
                }
                match prov {
                    AccountProvider::Qobuz => {
                        let q = format!("{artist} {title}");
                        if let Ok(hits) = crate::integrations::qobuz::search_tracks(
                            &q,
                            &vault.qobuz_user_auth_token,
                            &vault.qobuz_app_id,
                            5,
                        ) {
                            if let Some(best) = hits.first() {
                                if let Ok(url) = crate::integrations::qobuz::get_track_stream_url(
                                    &best.id,
                                    &vault.qobuz_user_auth_token,
                                    &vault.qobuz_app_id,
                                    &vault.qobuz_app_secret,
                                ) {
                                    return Some((addon.name.clone(), url));
                                }
                            }
                        }
                        continue;
                    }
                    AccountProvider::Deezer => {
                        let q = format!("{artist} {title}");
                        if let Ok(hits) = crate::integrations::deezer::search_tracks(&q, 5) {
                            if let Some(best) = hits.first() {
                                let cache_dir = crate::storage::persistence::data_root_dir().join("cache").join("deezer_streams");
                                if let Ok(path) = crate::integrations::deezer::stream_track_to_cache(
                                    best,
                                    &vault.deezer_arl,
                                    &vault.deezer_api_token,
                                    &cache_dir,
                                ) {
                                    return Some((addon.name.clone(), path.to_string_lossy().to_string()));
                                }
                            }
                        }
                        continue;
                    }
                    AccountProvider::Tidal => {
                        let q = format!("{artist} {title}");
                        if let Ok(hits) = crate::integrations::streaming::tidal_native_search_tracks(
                            &q,
                            &vault.tidal_access_token,
                            &vault.tidal_country_code,
                            5,
                        ) {
                            if let Some(best) = hits.first() {
                                let cache_dir = crate::storage::persistence::data_root_dir().join("cache").join("tidal");
                                if let Ok(dl) = crate::integrations::streaming::tidal_native_download_to(
                                    best,
                                    &vault.tidal_access_token,
                                    &vault.tidal_refresh_token,
                                    &vault.tidal_client_id,
                                    &vault.tidal_country_code,
                                    &cache_dir,
                                    true,
                                    false,
                                ) {
                                    return Some((addon.name.clone(), dl.path.to_string_lossy().to_string()));
                                }
                            }
                        }
                        continue;
                    }
                }
            }
            let Some(secret) = vault.addon_secrets.get(&addon.id) else {
                continue;
            };
            let base = crate::integrations::streaming::tidal_base_url(
                &secret.endpoint_url,
                &secret.manifest_json,
            );
            if !base.is_empty() {
                if let Ok((_item, dl)) = crate::integrations::streaming::tidal_find_and_download_exact(
                    &base,
                    title,
                    artist,
                    album,
                    0.0,
                    &crate::storage::persistence::data_root_dir().join("cache"),
                ) {
                    return Some((addon.name.clone(), dl.path.to_string_lossy().to_string()));
                }
            }
            let url = secret
                .endpoint_url
                .replace("{title}", &url_encode_simple(title))
                .replace("{artist}", &url_encode_simple(artist))
                .replace("{album}", &url_encode_simple(album))
                .replace("{id}", &url_encode_simple(video_id));
            let mut req = ureq::get(&url)
                .timeout(std::time::Duration::from_secs(5))
                .set("User-Agent", "ReChord-PC/1.12");
            if !secret.api_key.is_empty() {
                req = req.set("Authorization", &format!("Bearer {}", secret.api_key));
            }
            if let Ok(resp) = req.call() {
                if let Ok(val) = resp.into_json::<Value>() {
                    for key in ["streamUrl", "stream_url", "url", "audioUrl"] {
                        if let Some(u) = val.get(key).and_then(|v| v.as_str()) {
                            if u.starts_with("http") {
                                return Some((addon.name.clone(), u.to_string()));
                            }
                        }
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
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}


impl AddonRegistry {
    pub fn resolve_lyrics_from_addons(
        &self,
        vault: &SecureSecrets,
        title: &str,
        artist: &str,
        album: &str,
        video_id: &str,
    ) -> Option<(String, String)> {
        let mut providers: Vec<&AddonMetadata> = self.addons.iter().filter(|a| a.enabled && a.kind == AddonKind::LyricsProvider && !a.is_builtin).collect();
        providers.sort_by_key(|a| a.priority);
        for addon in providers {
            let Some(secret) = vault.addon_secrets.get(&addon.id) else { continue; };
            let url = secret.endpoint_url
                .replace("{title}", &url_encode_simple(title))
                .replace("{artist}", &url_encode_simple(artist))
                .replace("{album}", &url_encode_simple(album))
                .replace("{id}", &url_encode_simple(video_id));
            let mut req = ureq::get(&url).timeout(std::time::Duration::from_secs(4)).set("User-Agent", "ReChord-PC/1.16");
            if !secret.api_key.is_empty() { req = req.set("Authorization", &format!("Bearer {}", secret.api_key)); }
            if let Ok(resp) = req.call() {
                if let Ok(val) = resp.into_json::<Value>() {
                    for key in ["syncedLyrics", "synced_lyrics", "lrc", "lyrics", "plainLyrics", "text"] {
                        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
                            let t = s.trim();
                            if !t.is_empty() { return Some((t.to_string(), format!("Add-on: {}", addon.name))); }
                        }
                    }
                }
            }
        }
        let mut audio_addons: Vec<&AddonMetadata> = self.addons.iter().filter(|a| a.enabled && a.kind == AddonKind::HiResAudio).collect();
        audio_addons.sort_by_key(|a| a.priority);
        for addon in audio_addons {
            let Some(secret) = vault.addon_secrets.get(&addon.id) else { continue; };
            let base = crate::integrations::streaming::tidal_base_url(&secret.endpoint_url, &secret.manifest_json);
            if base.is_empty() { continue; }
            if let Ok(items) = crate::integrations::streaming::tidal_search_with_hints(&base, title, artist) {
                if let Some(best) = items.iter().find(|it| {
                    crate::lyrics::strict_recording_match(title, artist, &it.title, &it.artist, it.duration_secs, 0.0)
                }) {
                    let meta = crate::integrations::streaming::tidal_fetch_metadata(&base, &best.opaque_id);
                    if !meta.lyrics.trim().is_empty() {
                        return Some((meta.lyrics, format!("Add-on ({}): metadata", addon.name)));
                    }
                }
            }
        }
        None
    }
}
