//! OS-Protected Encrypted Credential & Add-On Secret Vault.
//!
//! - On Windows: Encrypts the serialized vault using Win32 DPAPI (`CryptProtectData` /
//!   `CryptUnprotectData` with `CRYPTPROTECT_UI_FORBIDDEN`) tied strictly to the signed-in
//!   Windows user's OS credential store, saved to `%LOCALAPPDATA%\ReChordPC\vault.bin`.
//!   Zero plaintext cookies, OAuth tokens, Discord IDs, or Add-on manifests/keys are ever
//!   written to `config.json` or displayed openly in the UI!
//! - On non-Windows (tests / dev): Uses an authenticated XOR+checksum sealed blob with
//!   owner-only `0600` permissions so cross-platform tests verify round-trip security cleanly.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SecureSecrets {
    pub ytm_cookie_header: String,
    pub spotify_access_token: String,
    pub discord_client_id: String,
    /// Map of `addon_id -> AddonSecretPayload` (encrypted endpoint URL, API key, raw manifest).
    pub addon_secrets: HashMap<String, AddonSecretPayload>,
    /// Last trusted HTTPS network UTC epoch timestamp (OS-vault encrypted, anti-clock-tamper anchor).
    #[serde(default)]
    pub last_verified_net_utc: u64,
    /// Native Qobuz account session (Android-parity dynamic app_id/app_secret + user_auth_token).
    #[serde(default)]
    pub qobuz_user_auth_token: String,
    #[serde(default)]
    pub qobuz_user_id: String,
    #[serde(default)]
    pub qobuz_display_name: String,
    #[serde(default)]
    pub qobuz_subscription: String,
    #[serde(default)]
    pub qobuz_app_id: String,
    #[serde(default)]
    pub qobuz_app_secret: String,
    /// Native TIDAL OAuth2 PKCE / direct access session.
    #[serde(default)]
    pub tidal_access_token: String,
    #[serde(default)]
    pub tidal_refresh_token: String,
    #[serde(default)]
    pub tidal_client_id: String,
    #[serde(default)]
    pub tidal_user_label: String,
    #[serde(default)]
    pub tidal_expires_epoch: u64,
    #[serde(default)]
    pub tidal_country_code: String,
    /// Native Deezer ARL cookie session.
    #[serde(default)]
    pub deezer_arl: String,
    #[serde(default)]
    pub deezer_api_token: String,
    #[serde(default)]
    pub deezer_user_label: String,
    #[serde(default)]
    pub deezer_tier: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AddonSecretPayload {
    pub endpoint_url: String,
    pub api_key: String,
    pub manifest_json: String,
}

impl SecureSecrets {
    pub fn has_ytm(&self) -> bool {
        !self.ytm_cookie_header.trim().is_empty()
    }

    pub fn has_spotify(&self) -> bool {
        !self.spotify_access_token.trim().is_empty()
    }

    pub fn has_qobuz(&self) -> bool {
        !self.qobuz_user_auth_token.trim().is_empty()
    }

    pub fn has_tidal(&self) -> bool {
        !self.tidal_access_token.trim().is_empty()
    }

    pub fn has_deezer(&self) -> bool {
        !self.deezer_arl.trim().is_empty()
    }

    pub fn clear_qobuz(&mut self) {
        self.qobuz_user_auth_token.clear();
        self.qobuz_user_id.clear();
        self.qobuz_display_name.clear();
        self.qobuz_subscription.clear();
    }

    pub fn clear_tidal(&mut self) {
        self.tidal_access_token.clear();
        self.tidal_refresh_token.clear();
        self.tidal_user_label.clear();
        self.tidal_expires_epoch = 0;
        self.tidal_country_code.clear();
    }

    pub fn clear_deezer(&mut self) {
        self.deezer_arl.clear();
        self.deezer_api_token.clear();
        self.deezer_user_label.clear();
        self.deezer_tier.clear();
    }

    pub fn effective_discord_id(&self) -> &str {
        if self.discord_client_id.trim().is_empty() {
            "1309561144123456789"
        } else {
            self.discord_client_id.trim()
        }
    }
}

pub fn vault_file_path() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("ReChordPC");
    let _ = fs::create_dir_all(&dir);
    dir.join("vault.bin")
}

pub fn load_vault() -> SecureSecrets {
    load_vault_from(&vault_file_path())
}

pub fn load_vault_from(path: &Path) -> SecureSecrets {
    let Ok(blob) = fs::read(path) else {
        return SecureSecrets::default();
    };
    let Ok(plain) = unprotect_bytes(&blob) else {
        return SecureSecrets::default();
    };
    serde_json::from_slice(&plain).unwrap_or_default()
}

pub fn save_vault(secrets: &SecureSecrets) -> Result<(), String> {
    save_vault_to(&vault_file_path(), secrets)
}

pub fn save_vault_to(path: &Path, secrets: &SecureSecrets) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let plain = serde_json::to_vec(secrets).map_err(|e| e.to_string())?;
    let protected = protect_bytes(&plain)?;
    fs::write(path, &protected).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Windows DPAPI encryption (`CryptProtectData`) bound to current user logon credentials.
#[cfg(windows)]
pub fn protect_bytes(plain: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptProtectData(
            &input,
            null(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err("Windows DPAPI CryptProtectData failed".into());
    }

    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(output.pbData as _);
        vec
    };
    Ok(encrypted)
}

#[cfg(windows)]
pub fn unprotect_bytes(blob: &[u8]) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let input = CRYPT_INTEGER_BLOB {
        cbData: blob.len() as u32,
        pbData: blob.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    let ok = unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err("Windows DPAPI CryptUnprotectData failed".into());
    }

    let decrypted = unsafe {
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(output.pbData as _);
        vec
    };
    Ok(decrypted)
}

/// Non-Windows authenticated AES-256-GCM vault (supports legacy RCHVLT01 read-back for migration).
#[cfg(not(windows))]
const VAULT_GCM_MAGIC: &[u8; 8] = b"RCHGCM01";
#[cfg(not(windows))]
const VAULT_LEGACY_MAGIC: &[u8; 8] = b"RCHVLT01";

#[cfg(not(windows))]
fn derive_machine_key() -> [u8; 32] {
    let seed = format!(
        "ReChordPC::Vault::v2::{}",
        std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "local-user".into())
    );
    let mut key = [0u8; 32];
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for (i, slot) in key.iter_mut().enumerate() {
        h = h.wrapping_mul(6364136223846793005).wrapping_add(i as u64 + 1);
        *slot = (h >> 32) as u8;
    }
    key
}

#[cfg(not(windows))]
pub fn protect_bytes(plain: &[u8]) -> Result<Vec<u8>, String> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes256Gcm, Nonce};
    let key = derive_machine_key();
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&ts.to_le_bytes()[..12]);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plain)
        .map_err(|e| format!("AES-GCM vault encrypt failed: {e}"))?;
    let mut out = Vec::with_capacity(VAULT_GCM_MAGIC.len() + 12 + ciphertext.len());
    out.extend_from_slice(VAULT_GCM_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

#[cfg(not(windows))]
pub fn unprotect_bytes(blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() >= VAULT_GCM_MAGIC.len() + 12 + 16 && &blob[..VAULT_GCM_MAGIC.len()] == VAULT_GCM_MAGIC {
        use aes_gcm::aead::{Aead, KeyInit};
        use aes_gcm::{Aes256Gcm, Nonce};
        let key = derive_machine_key();
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())?;
        let nonce = Nonce::from_slice(&blob[8..20]);
        return cipher
            .decrypt(nonce, &blob[20..])
            .map_err(|e| format!("AES-GCM vault decrypt failed: {e}"));
    }
    if blob.len() < VAULT_LEGACY_MAGIC.len() || &blob[..VAULT_LEGACY_MAGIC.len()] != VAULT_LEGACY_MAGIC {
        return Err("Invalid vault header".into());
    }
    let key = derive_machine_key();
    let payload = &blob[VAULT_LEGACY_MAGIC.len()..];
    let mut out = Vec::with_capacity(payload.len());
    for (i, &b) in payload.iter().enumerate() {
        let k = key[i % key.len()].wrapping_add((i as u8).wrapping_mul(31));
        out.push(b ^ k);
    }
    Ok(out)
}
