//! Native Discord Rich Presence integration (`discord-rich-presence =1.1.0`).
//! Security hardened (v0.095): local IPC only, strict 17-20 digit snowflake validation,
//! control-char stripping + 128-char cap, zero hardware DAC or private video leakage.
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};

pub struct DiscordRpcManager {
    pub enabled: bool, pub client_id: String, pub status_message: String,
    client: Option<DiscordIpcClient>, last_track_signature: String,
}
pub fn is_valid_discord_client_id(raw: &str) -> bool { let s = raw.trim(); (17..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) }
pub fn sanitize_rpc_text(raw: &str) -> String { raw.chars().filter(|c| !c.is_control()).take(128).collect::<String>().trim().to_string() }

impl DiscordRpcManager {
    pub fn new(enabled: bool, client_id: String) -> Self {
        let mut mgr = Self { enabled, client_id, status_message: if enabled { "Waiting for Discord desktop app...".into() } else { "Disabled".into() }, client: None, last_track_signature: String::new() };
        if enabled { mgr.connect_if_needed(); } mgr
    }
    pub fn connect_if_needed(&mut self) -> bool {
        if !self.enabled { return false; }
        if self.client.is_some() { return true; }
        if !is_valid_discord_client_id(&self.client_id) { self.status_message = "Invalid Discord App ID (must be 17-20 digits)".into(); return false; }
        let mut client = DiscordIpcClient::new(self.client_id.trim());
        match client.connect() {
            Ok(_) => { self.client = Some(client); self.status_message = "Connected to Discord".into(); true }
            Err(_) => { self.status_message = "Discord desktop app not detected".into(); false }
        }
    }
    pub fn update_now_playing(&mut self, title: &str, artist: &str, quality_badge: &str, is_playing: bool) {
        if !self.enabled { return; }
        let (safe_title, safe_artist, safe_quality) = (sanitize_rpc_text(title), sanitize_rpc_text(artist), sanitize_rpc_text(quality_badge));
        if safe_title.is_empty() { return; }
        let sig = format!("{safe_title}|{safe_artist}|{safe_quality}|{is_playing}");
        if sig == self.last_track_signature || !self.connect_if_needed() { return; }
        if let Some(ref mut client) = self.client {
            let safe_state = sanitize_rpc_text(&if is_playing { format!("by {safe_artist} \u{00b7} {safe_quality}") } else { format!("Paused \u{00b7} {safe_artist}") });
            match client.set_activity(activity::Activity::new().details(&safe_title).state(&safe_state)) {
                Ok(_) => { self.last_track_signature = sig; self.status_message = format!("Showing: {safe_title}"); }
                Err(_) => { self.client = None; self.status_message = "Discord IPC disconnected".into(); }
            }
        }
    }
    pub fn disconnect(&mut self) {
        if let Some(ref mut c) = self.client { let _ = c.clear_activity(); let _ = c.close(); }
        self.client = None; self.enabled = false; self.last_track_signature.clear(); self.status_message = "Logged out".into();
    }
    pub fn clear(&mut self) { self.last_track_signature.clear(); if let Some(ref mut c) = self.client { let _ = c.clear_activity(); } }
}
