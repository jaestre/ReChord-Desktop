//! Listen Together — 100% BitChord / ReChord Network-Conformant Relay Client (v0.095).
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use crossbeam_channel::{unbounded, Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const DEFAULT_RELAY_URL: &str = "https://bitchord-listen-together.onrender.com";
/// Default party server baked into ReChord Android builds (`LISTEN_TOGETHER_SERVER`
/// fallback in its `app/build.gradle.kts`). Its share link omits the server when the
/// app uses its default, so the PC has to know this relay to follow such invites.
pub const RECHORD_ANDROID_RELAY_URL: &str = "https://bitchord-listen-together.onrender.com";
const CODE_ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PartyQueueTrack { pub video_id: String, pub title: String, pub artist: String, pub duration_ms: u64, pub thumbnail_url: Option<String> }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ListenRoomState {
    pub room_code: String, pub host_name: String, pub track_title: String, pub track_artist: String,
    pub track_album: String, pub quality_badge: String, pub youtube_video_id: Option<String>,
    pub is_playing: bool, pub position_ms: u64, pub duration_ms: u64, pub updated_epoch_ms: u64,
    pub listener_count: usize, pub queue_seq: i64, pub queue_index: usize, pub queue_items: Vec<PartyQueueTrack>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenRole { Idle, Hosting, Joined { host_base_url: String, room_code: String } }
enum OutMsg { Text(String), Leave }
#[derive(Default)]
struct PartySnap {
    code: String, members: Vec<String>, host_only: bool, track_video_id: String, track_title: String,
    track_artist: String, duration_ms: u64, pos_ms: u64, anchor_ms: i64, playing: bool, seq: i64, queue_seq: i64,
}

pub struct ListenTogetherManager {
    pub enabled: bool, pub role: ListenRole, pub room_code: String, pub bind_port: u16, pub lan_ip: String,
    pub invite_http_url: String, pub invite_deep_link: String, pub status_text: String,
    pub shared_state: Arc<RwLock<ListenRoomState>>,
    out_tx: Option<Sender<OutMsg>>, worker: Option<thread::JoinHandle<()>>, relay_base: String, device_id: String,
    max_members: Arc<AtomicUsize>,
    active_relay: Arc<RwLock<String>>,
    members_shared: Arc<RwLock<Vec<String>>>, status_shared: Arc<RwLock<String>>, status_is_error: Arc<AtomicBool>,
    guest_control: Arc<AtomicBool>, clock_offset: Arc<AtomicI64>, last_poll_epoch: Arc<AtomicI64>,
    host_last_key: String, host_last_playing: bool, host_last_pos_ms: u64, host_last_sent: Instant,
}

fn lt_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(8))
            .build()
    })
}

fn mono_base() -> &'static Instant { static B: OnceLock<Instant> = OnceLock::new(); B.get_or_init(Instant::now) }
fn mono_ms() -> i64 { mono_base().elapsed().as_millis() as i64 }
fn epoch_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

pub fn generate_persistent_device_id() -> String {
    let mut s = epoch_ms() ^ ((std::process::id() as u64) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    let mut hex = String::with_capacity(16);
    for _ in 0..16 { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); hex.push_str(&format!("{:x}", (s >> 60) & 0xF)); }
    format!("rechord-pc-{hex}")
}

pub fn normalize_relay_url(input: &str) -> String {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() { return DEFAULT_RELAY_URL.to_string(); }
    if let Some(h) = s.strip_prefix("wss://") { format!("https://{h}") }
    else if let Some(h) = s.strip_prefix("ws://") { format!("http://{h}") }
    else if s.starts_with("http://") || s.starts_with("https://") { s.to_string() }
    else { format!("https://{s}") }
}
fn ws_url(base: &str) -> String {
    if let Some(s) = base.strip_prefix("https://") { format!("wss://{s}") } else if let Some(s) = base.strip_prefix("http://") { format!("ws://{s}") } else { base.to_string() }
}
pub fn normalize_room_code(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(6);
    for c in raw.trim().chars() {
        let mapped = match c.to_ascii_uppercase() { 'O' => '0', 'I' | 'L' => '1', c if c.is_ascii_alphanumeric() => c, _ => continue };
        out.push(mapped);
    }
    if out.len() == 6 && out.bytes().all(|b| CODE_ALPHABET.contains(&b)) { Some(out) } else { None }
}
fn percent_decode(s: &str) -> String {
    let (bytes, mut out, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() { if let Ok(h) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(h); i += 3; continue; } }
        out.push(bytes[i]); i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub fn check_relay_health(relay_url: &str) -> Result<String, String> {
    let base = normalize_relay_url(relay_url); let t0 = Instant::now();
    let hz = lt_agent().get(&format!("{base}/healthz")).set("User-Agent", "ReChord-PC/1.0.0").call().map_err(|e| format!("Relay unreachable ({base}): {e}"))?;
    let rtt_ms = t0.elapsed().as_millis();
    let time_ok = lt_agent().get(&format!("{base}/api/time")).set("User-Agent", "ReChord-PC/1.0.0").call().ok().and_then(|r| r.into_json::<Value>().ok()).and_then(|v| v.get("serverMs").and_then(Value::as_i64)).is_some();
    Ok(format!("Relay online ({base}) \u{00b7} HTTP {} \u{00b7} {} ms{}", hz.status(), rtt_ms, if time_ok { " \u{00b7} Clock sync OK" } else { "" }))
}

impl ListenTogetherManager {
    pub fn new(enabled: bool, relay_url: &str, host_name: &str) -> Self { Self::new_with_device(enabled, relay_url, host_name, "") }
    pub fn new_with_device(enabled: bool, relay_url: &str, host_name: &str, saved_device_id: &str) -> Self {
        let dev_id = if saved_device_id.trim().is_empty() { generate_persistent_device_id() } else { saved_device_id.trim().to_string() };
        let mut mgr = Self {
            enabled, role: ListenRole::Idle, room_code: String::new(), bind_port: 0, lan_ip: String::new(),
            invite_http_url: String::new(), invite_deep_link: String::new(), status_text: "Ready".into(),
            shared_state: Arc::new(RwLock::new(ListenRoomState::default())), out_tx: None, worker: None,
            relay_base: normalize_relay_url(relay_url), device_id: dev_id,
            max_members: Arc::new(AtomicUsize::new(5)),
            active_relay: Arc::new(RwLock::new(String::new())),
            members_shared: Arc::new(RwLock::new(Vec::new())), status_shared: Arc::new(RwLock::new("Ready".to_string())),
            status_is_error: Arc::new(AtomicBool::new(false)), guest_control: Arc::new(AtomicBool::new(false)),
            clock_offset: Arc::new(AtomicI64::new(0)), last_poll_epoch: Arc::new(AtomicI64::new(0)),
            host_last_key: String::new(), host_last_playing: false, host_last_pos_ms: 0, host_last_sent: Instant::now(),
        };
        if enabled { mgr.start_hosting(relay_url, host_name); }
        mgr
    }
    pub fn device_id(&self) -> &str { &self.device_id }
    pub fn set_device_id(&mut self, id: &str) { if !id.trim().is_empty() { self.device_id = id.trim().to_string(); } }
    pub fn status_shared_string(&self) -> String { self.status_shared.read().map(|s| s.clone()).unwrap_or_else(|_| self.status_text.clone()) }
    pub fn status_is_terminal_error(&self) -> bool { self.status_is_error.load(Ordering::Relaxed) }
    pub fn relay_base(&self) -> &str { &self.relay_base }
    /// Maximum listeners in this PC's room (2..=10, default 5).
    pub fn max_members(&self) -> usize { self.max_members.load(Ordering::Relaxed).clamp(2, 10) }
    /// Sets the room capacity. While hosting it is also sent to the relay.
    pub fn set_max_members(&mut self, n: usize) {
        let n = n.clamp(2, 10);
        self.max_members.store(n, Ordering::Relaxed);
        if self.role == ListenRole::Hosting {
            if let Some(tx) = &self.out_tx {
                let _ = tx.send(OutMsg::Text(json!({ "type": "control", "action": "setMaxMembers", "maxMembers": n }).to_string()));
            }
        }
    }
    /// Mirror the relay the worker actually reached (it may have fallen back
    /// from a stale saved URL) into the UI-facing field used by invite links.
    pub fn sync_active_relay(&mut self) {
        if let Ok(active) = self.active_relay.read() {
            if !active.is_empty() && *active != self.relay_base { self.relay_base = active.clone(); }
        }
    }
    pub fn members(&self) -> Vec<String> { self.members_shared.read().map(|m| m.clone()).unwrap_or_default() }
    pub fn guest_control(&self) -> bool { self.guest_control.load(Ordering::Relaxed) }
    fn set_status(&self, msg: impl Into<String>, is_error: bool) { self.status_is_error.store(is_error, Ordering::Relaxed); if let Ok(mut s) = self.status_shared.write() { *s = msg.into(); } }
    fn spawn_worker(&mut self, create: bool, code: String, name: String, initial_status: String, init_state: ListenRoomState) {
        self.shared_state = Arc::new(RwLock::new(init_state));
        self.members_shared = Arc::new(RwLock::new(Vec::new()));
        self.status_shared = Arc::new(RwLock::new(initial_status));
        self.status_is_error = Arc::new(AtomicBool::new(false));
        self.guest_control = Arc::new(AtomicBool::new(false));
        self.clock_offset = Arc::new(AtomicI64::new(0));
        self.last_poll_epoch = Arc::new(AtomicI64::new(0));
        self.active_relay = Arc::new(RwLock::new(self.relay_base.clone()));
        let (out_tx, out_rx) = unbounded::<OutMsg>(); self.out_tx = Some(out_tx);
        let (shared, members_shared, status_shared, status_is_error, guest_control, clock_offset, base, active_relay) = (
            Arc::clone(&self.shared_state), Arc::clone(&self.members_shared), Arc::clone(&self.status_shared),
            Arc::clone(&self.status_is_error), Arc::clone(&self.guest_control), Arc::clone(&self.clock_offset), self.relay_base.clone(),
            Arc::clone(&self.active_relay),
        );
        let device_id = self.device_id.clone(); let user_id = device_id.clone();
        let max_members = Arc::clone(&self.max_members);
        self.worker = Some(thread::spawn(move || { run_conn(create, code, name, base, user_id, device_id, out_rx, shared, members_shared, status_shared, status_is_error, guest_control, clock_offset, active_relay, max_members); }));
    }
    pub fn start_hosting(&mut self, relay_url: &str, host_name: &str) {
        self.stop_hosting(); self.relay_base = normalize_relay_url(relay_url); self.role = ListenRole::Hosting;
        self.room_code.clear(); self.invite_http_url.clear(); self.invite_deep_link.clear(); self.host_last_key.clear();
        let init = ListenRoomState { host_name: host_name.to_string(), listener_count: 1, ..Default::default() };
        self.spawn_worker(true, String::new(), host_name.to_string(), "Connecting to the Listen Together relay\u{2026}".into(), init);
    }
    pub fn stop_hosting(&mut self) {
        // Ending a party should silence the remaining listeners: the relay
        // otherwise keeps the playback running while it hands the host role
        // to another member.
        if self.role == ListenRole::Hosting {
            if let Some(tx) = &self.out_tx {
                let _ = tx.send(OutMsg::Text(json!({ "type": "control", "action": "pause" }).to_string()));
            }
        }
        if let Some(tx) = self.out_tx.take() { let _ = tx.send(OutMsg::Leave); }
        self.worker = None; self.role = ListenRole::Idle; self.set_status("Stopped", false);
        if let Ok(mut st) = self.shared_state.write() { st.listener_count = 0; }
    }
    pub fn leave_room(&mut self) { self.stop_hosting(); }
    pub fn reconcile_worker_exit(&mut self) {
        if !matches!(&self.worker, Some(h) if h.is_finished()) { return; }
        if let Some(h) = self.worker.take() { let _ = h.join(); }
        if self.role == ListenRole::Idle { return; }
        self.role = ListenRole::Idle; self.room_code.clear(); self.invite_http_url.clear(); self.invite_deep_link.clear();
        if let Ok(mut st) = self.shared_state.write() { st.room_code.clear(); st.host_name.clear(); st.listener_count = 0; }
        if let Ok(mut m) = self.members_shared.write() { m.clear(); }
        let st = self.status_shared_string();
        if st.starts_with("Connected to room") || st.starts_with("Reconnecting") { self.set_status("Connection to the room ended", true); }
    }
    pub fn send_guest_control(&self, action: &str, position_ms: Option<u64>) {
        if !matches!(self.role, ListenRole::Joined { .. }) || !self.guest_control() { return; }
        if let Some(out_tx) = &self.out_tx {
            let mut obj = json!({ "type": "control", "action": action });
            if let Some(pos) = position_ms { obj["positionMs"] = json!(pos); }
            let _ = out_tx.send(OutMsg::Text(obj.to_string()));
        }
    }
    pub fn publish_host_playback(&mut self, queue: &[crate::library::TrackEntry], index: usize, is_playing: bool, position_ms: u64) {
        if self.role != ListenRole::Hosting { return; }
        let Some(out_tx) = &self.out_tx else { return };
        let Some(track) = queue.get(index) else { return };
        let ytid = track.youtube_video_id.clone().unwrap_or_default(); if ytid.is_empty() { return; }
        let (key, now) = (format!("{ytid}|{}|{}", track.title, track.artist), Instant::now());
        let item_of = |t: &crate::library::TrackEntry| -> Value {
            let mut m = serde_json::Map::new();
            m.insert("videoId".into(), Value::String(t.youtube_video_id.clone().unwrap_or_default()));
            m.insert("title".into(), Value::String(t.title.clone())); m.insert("artist".into(), Value::String(t.artist.clone()));
            m.insert("durationMs".into(), json!((t.duration_secs.max(0.0) * 1000.0) as u64));
            if let Some(cover) = &t.cover_url { m.insert("thumbnailUrl".into(), Value::String(cover.clone())); }
            m.insert("fromAutoplay".into(), Value::Bool(false)); Value::Object(m)
        };
        if key != self.host_last_key {
            let (from, to) = (index.saturating_sub(5), (index + 11).min(queue.len()).max(index.saturating_sub(5)));
            let window: Vec<&crate::library::TrackEntry> = queue[from..to].iter().filter(|t| t.youtube_video_id.as_deref().map(|v| !v.is_empty()).unwrap_or(false)).collect();
            let rel_index = window.iter().position(|t| std::ptr::eq(*t, track)).unwrap_or(0);
            let items: Vec<Value> = window.iter().map(|t| item_of(t)).collect();
            let _ = out_tx.send(OutMsg::Text(json!({ "type": "control", "action": "setTrack", "track": item_of(track), "positionMs": position_ms, "isPlaying": is_playing }).to_string()));
            if !items.is_empty() { let _ = out_tx.send(OutMsg::Text(json!({ "type": "control", "action": "setQueue", "queue": items, "queueIndex": rel_index }).to_string())); }
            self.host_last_key = key; self.host_last_playing = is_playing; self.host_last_pos_ms = position_ms; self.host_last_sent = now;
        } else if is_playing != self.host_last_playing {
            let _ = out_tx.send(OutMsg::Text(json!({ "type": "control", "action": if is_playing { "play" } else { "pause" }, "positionMs": position_ms }).to_string()));
            self.host_last_playing = is_playing; self.host_last_pos_ms = position_ms; self.host_last_sent = now;
        } else if (position_ms as i64 - self.host_last_pos_ms as i64).abs() > 1500 && now.duration_since(self.host_last_sent) > Duration::from_millis(800) {
            let _ = out_tx.send(OutMsg::Text(json!({ "type": "control", "action": "seek", "positionMs": position_ms }).to_string()));
            self.host_last_pos_ms = position_ms; self.host_last_sent = now;
        } else if now.duration_since(self.host_last_sent) >= Duration::from_secs(10) {
            let _ = out_tx.send(OutMsg::Text(json!({ "type": "report", "positionMs": position_ms, "isPlaying": is_playing }).to_string()));
            self.host_last_pos_ms = position_ms; self.host_last_sent = now;
        }
    }
    pub fn set_guest_control(&mut self, on: bool) {
        self.guest_control.store(on, Ordering::Relaxed);
        if let Some(out_tx) = &self.out_tx { let _ = out_tx.send(OutMsg::Text(json!({ "type": "control", "action": "setHostOnlyControl", "enabled": !on }).to_string())); }
    }
    pub fn parse_invite_link(input: &str) -> Option<(String, String)> { Self::parse_invite_link_with_base(input, DEFAULT_RELAY_URL) }
    pub fn parse_invite_link_with_base(input: &str, fallback_base: &str) -> Option<(String, String)> {
        let raw = input.trim(); if raw.is_empty() { return None; }
        if !(raw.contains("://") || raw.contains('/')) { return normalize_room_code(raw).map(|c| (fallback_base.to_string(), c)); }
        let tokens: Vec<&str> = raw.split(['/', '?', '&', '#', '=']).filter(|s| !s.is_empty()).collect();
        let mut code = None;
        for (i, seg) in tokens.iter().enumerate() {
            if seg.eq_ignore_ascii_case("invite") || seg.eq_ignore_ascii_case("party") || seg.eq_ignore_ascii_case("listen") || seg.eq_ignore_ascii_case("room") {
                if let Some(next) = tokens.get(i + 1) { if let Some(c) = normalize_room_code(next) { code = Some(c); break; } }
            }
        }
        let code = code.or_else(|| tokens.iter().rev().find_map(|s| normalize_room_code(s)))?;
        let base = match raw.find("://") {
            Some(pos) => {
                let scheme = raw[..pos].to_ascii_lowercase();
                if matches!(scheme.as_str(), "http" | "https" | "ws" | "wss") {
                    let host = raw[pos + 3..].split('/').next().unwrap_or_default();
                    if host.eq_ignore_ascii_case("bitchord.kushagrasingh.in") { fallback_base.to_string() } else { normalize_relay_url(&format!("{scheme}://{host}")) }
                } else { fallback_base.to_string() }
            }
            None => fallback_base.to_string(),
        };
        let base = raw.split("server=").nth(1).and_then(|r| r.split(['&', '#']).next()).map(percent_decode).filter(|s| !s.trim().is_empty()).map(|s| normalize_relay_url(&s)).unwrap_or(base);
        Some((base, code))
    }
    pub fn join_room(&mut self, invite_input: &str) -> Result<ListenRoomState, String> { let fb = self.relay_base.clone(); self.join_room_with(invite_input, &fb, "ReChord Listener") }
    pub fn join_room_with(&mut self, invite_input: &str, relay_url: &str, display_name: &str) -> Result<ListenRoomState, String> {
        let fb = normalize_relay_url(relay_url);
        let (base, code) = Self::parse_invite_link_with_base(invite_input, &fb).ok_or_else(|| "No valid 6-character room code found \u{2014} paste the 6-character code or invite link.".to_string())?;
        self.stop_hosting(); self.relay_base = base.clone();
        self.role = ListenRole::Joined { host_base_url: base, room_code: code.clone() }; self.room_code = code.clone();
        let name = if display_name.trim().is_empty() { "ReChord Listener".to_string() } else { display_name.trim().to_string() };
        let init = ListenRoomState { room_code: code.clone(), ..Default::default() };
        self.spawn_worker(false, code.clone(), name, format!("Joining room {code}\u{2026}"), init);
        Ok(self.shared_state.read().map(|s| s.clone()).unwrap_or_default())
    }
    pub fn poll_joined_room(&self) -> Option<Result<ListenRoomState, String>> {
        let snap = self.shared_state.read().ok()?.clone();
        if snap.room_code.is_empty() && snap.track_title.is_empty() {
            return None;
        }
        self.last_poll_epoch.store(snap.updated_epoch_ms as i64, Ordering::Relaxed);
        let mut adjusted = snap;
        if adjusted.is_playing && adjusted.updated_epoch_ms > 0 {
            let now_srv_ms = mono_ms() + self.clock_offset.load(Ordering::Relaxed);
            let age = (now_srv_ms - adjusted.updated_epoch_ms as i64).max(0) as u64;
            adjusted.position_ms = adjusted.position_ms.saturating_add(age);
            if adjusted.duration_ms > 0 && adjusted.position_ms > adjusted.duration_ms {
                adjusted.position_ms = adjusted.duration_ms;
            }
        }
        Some(Ok(adjusted))
    }
}

fn sample_http_time_offset(base: &str, offset: &AtomicI64) {
    let t0 = mono_ms();
    if let Ok(resp) = lt_agent().get(&format!("{base}/api/time")).set("User-Agent", "ReChord-PC/1.0.0").call() {
        let t1 = mono_ms();
        if let Ok(v) = resp.into_json::<Value>() { if let Some(sm) = v.get("serverMs").and_then(Value::as_i64) { offset.store(sm - (t0 + (t1 - t0) / 2), Ordering::Relaxed); } }
    }
}
fn party_words(code: &str, msg: &str) -> String {
    match code {
        "no_such_party" | "not_found" => "No party with that code on this server. Verify the code and Relay Server URL".into(),
        "party_full" | "full" => "That party is full (max 5 devices)".into(),
        "host_only" => "Only the host can control the music".into(),
        "taken" => "That room already exists".into(),
        "rate_limited" | "create_rate_limited" => "Slow down a little and try again".into(),
        "bad_token" | "unauthorized" => "The relay no longer recognizes this device in that party".into(),
        "server_full" => "The party server is full; try again in a moment".into(),
        _ if !msg.is_empty() => msg.to_string(), _ if !code.is_empty() => code.to_string(), _ => "Listen Together relay error".into(),
    }
}
fn text_of(v: &Value, k: &str) -> String { v.get(k).and_then(Value::as_str).unwrap_or_default().to_string() }
fn num_of(v: &Value, k: &str) -> i64 { v.get(k).and_then(Value::as_i64).unwrap_or(0) }
fn flag_of(v: &Value, k: &str) -> bool { v.get(k).and_then(Value::as_bool).unwrap_or(false) }
fn members_of(v: &Value) -> Vec<String> { v.get("members").and_then(Value::as_array).map(|a| a.iter().map(|m| text_of(m, "displayName")).filter(|s| !s.is_empty()).collect()).unwrap_or_default() }
fn host_name_of(v: &Value) -> String { if let Some(arr) = v.get("members").and_then(Value::as_array) { for m in arr { if flag_of(m, "isHost") { return text_of(m, "displayName"); } } } String::new() }
fn parse_queue_items(q: &Value) -> Vec<PartyQueueTrack> {
    q.get("items").or_else(|| q.get("queue")).and_then(Value::as_array).map(|arr| {
        arr.iter().filter_map(|it| { let vid = text_of(it, "videoId"); if vid.is_empty() { return None; } let th = text_of(it, "thumbnailUrl"); Some(PartyQueueTrack { video_id: vid, title: text_of(it, "title"), artist: text_of(it, "artist"), duration_ms: num_of(it, "durationMs").max(0) as u64, thumbnail_url: if th.is_empty() { None } else { Some(th) } }) }).collect()
    }).unwrap_or_default()
}
fn apply_queue_to(snap: &mut PartySnap, q: &Value, st: &mut ListenRoomState) {
    if !q.is_object() { return; }
    let qseq = num_of(q, "seq").max(num_of(q, "queueSeq")); if qseq > 0 { snap.queue_seq = qseq; st.queue_seq = qseq; }
    st.queue_index = num_of(q, "index").max(num_of(q, "queueIndex")).max(0) as usize;
    let items = parse_queue_items(q); if !items.is_empty() || q.get("items").is_some() || q.get("queue").is_some() { st.queue_items = items; }
}
fn apply_snapshot(snap: &mut PartySnap, shared: &Arc<RwLock<ListenRoomState>>, members_shared: &Arc<RwLock<Vec<String>>>, guest_control: &Arc<AtomicBool>, v: &Value, offset: &AtomicI64) {
    let party = v.get("party").cloned().unwrap_or(Value::Null); let server_ms = num_of(v, "serverMs");
    let code = text_of(&party, "code"); if !code.is_empty() { snap.code = code; }
    snap.members = members_of(&party); snap.host_only = flag_of(&party, "hostOnlyControl"); guest_control.store(!snap.host_only, Ordering::Relaxed);
    if let Ok(mut st) = shared.write() {
        st.room_code = snap.code.clone(); let hn = host_name_of(&party); if !hn.is_empty() { st.host_name = hn; } st.listener_count = snap.members.len();
        if let Some(pb) = party.get("playback") { snap.seq = 0; apply_playback_to(snap, pb, &mut st, offset); }
        if let Some(q) = party.get("queue") { apply_queue_to(snap, q, &mut st); }
    }
    if let Ok(mut m) = members_shared.write() { *m = snap.members.clone(); }
    if server_ms != 0 { offset.store(server_ms - mono_ms(), Ordering::Relaxed); }
}
fn apply_playback_to(snap: &mut PartySnap, pb: &Value, st: &mut ListenRoomState, offset: &AtomicI64) -> bool {
    if !pb.is_object() { return false; }
    let state_qseq = num_of(pb, "queueSeq");
    let q_drift = state_qseq > 0 && state_qseq != snap.queue_seq;
    let seq = num_of(pb, "seq");
    if seq != 0 && seq <= snap.seq {
        return q_drift;
    }
    snap.seq = seq;
    snap.playing = flag_of(pb, "isPlaying");
    snap.pos_ms = num_of(pb, "positionMs").max(0) as u64;
    snap.anchor_ms = num_of(pb, "anchorMs");
    if let Some(t) = pb.get("track").filter(|t| t.is_object()) {
        snap.track_video_id = text_of(t, "videoId");
        snap.track_title = text_of(t, "title");
        snap.track_artist = text_of(t, "artist");
        snap.duration_ms = num_of(t, "durationMs").max(0) as u64;
    } else {
        snap.track_video_id.clear();
        snap.track_title.clear();
        snap.duration_ms = 0;
    }
    st.track_title = snap.track_title.clone();
    st.track_artist = snap.track_artist.clone();
    st.track_album = String::new();
    st.youtube_video_id = if snap.track_video_id.is_empty() { None } else { Some(snap.track_video_id.clone()) };
    st.is_playing = snap.playing;
    st.position_ms = snap.pos_ms;
    st.duration_ms = snap.duration_ms;
    let fallback_srv_ms = (mono_ms() + offset.load(Ordering::Relaxed)).max(1) as u64;
    st.updated_epoch_ms = if snap.anchor_ms > 0 { snap.anchor_ms as u64 } else { fallback_srv_ms };
    st.queue_index = num_of(pb, "queueIndex").max(0) as usize;
    q_drift
}
enum End { Done(Option<String>), Refused(String), Dropped(String) }
fn rest_leave(base: &str, code: &str, token: &str) { if !token.is_empty() && !code.is_empty() { let _ = lt_agent().post(&format!("{base}/api/parties/{code}/leave")).set("Authorization", &format!("Bearer {token}")).call(); } }
#[allow(clippy::too_many_arguments)]
fn run_conn(mut create: bool, mut code: String, name: String, mut base: String, user_id: String, device_id: String, out_rx: Receiver<OutMsg>, shared: Arc<RwLock<ListenRoomState>>, members_shared: Arc<RwLock<Vec<String>>>, status_shared: Arc<RwLock<String>>, status_is_error: Arc<AtomicBool>, guest_control: Arc<AtomicBool>, offset: Arc<AtomicI64>, active_relay: Arc<RwLock<String>>, max_members: Arc<AtomicUsize>) {
    let set_status = |msg: &str, is_err: bool| { status_is_error.store(is_err, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = msg.to_string(); } };
    let clip = |s: &str, n: usize| -> String { s.trim().chars().take(n).collect::<String>() };
    let display_name = { let n = clip(&name, 80); if n.is_empty() { "Guest".to_string() } else { n } };
    let (mut token, mut held_token, mut device_id, mut snap, mut fails) = (String::new(), String::new(), device_id, PartySnap::default(), 0u32);
    let was_host = create;
    // Try the requested relay first, then the canonical BitChord relay, then the
    // relay ReChord Android builds default to. The Android share link omits the
    // server when the app uses its default, which is why a bare invite can point
    // at the wrong host.
    let mut relay_candidates: Vec<String> = Vec::new();
    for candidate in [base.clone(), DEFAULT_RELAY_URL.to_string(), RECHORD_ANDROID_RELAY_URL.to_string()] {
        let normalized = normalize_relay_url(&candidate);
        if !relay_candidates.iter().any(|r| normalize_relay_url(r).eq_ignore_ascii_case(&normalized)) {
            relay_candidates.push(normalized);
        }
    }
    let mut relay_idx = 0usize;
    if let Ok(mut active) = active_relay.write() { *active = base.clone(); }
    sample_http_time_offset(&base, &offset);
    'outer: loop {
        if token.is_empty() {
            let url = if create { format!("{base}/api/parties") } else { format!("{base}/api/parties/{code}/join") };
            let mut body = json!({ "userId": clip(&user_id, 128), "deviceId": clip(&device_id, 128), "displayName": display_name });
            if create { body["maxMembers"] = json!(max_members.load(Ordering::Relaxed).clamp(2, 10)); }
            let mut req = lt_agent().post(&url).set("Content-Type", "application/json").set("User-Agent", "ReChord-PC/1.0.0");
            if !create && !held_token.is_empty() { req = req.set("Authorization", &format!("Bearer {held_token}")); }
            match req.send_json(body) {
                Ok(r) => {
                    let v: Value = r.into_json().unwrap_or(Value::Null);
                    let mut rc = text_of(&v, "code"); if rc.is_empty() { rc = v.get("party").map(|p| text_of(p, "code")).unwrap_or_default(); }
                    code = rc; token = text_of(&v, "token"); held_token = token.clone();
                    if code.is_empty() || token.is_empty() { set_status("The relay did not return a room code/token. Try again.", true); return; }
                    apply_snapshot(&mut snap, &shared, &members_shared, &guest_control, &v, &offset);
                    set_status(&format!("Connected to room {code}"), false); create = false;
                }
                Err(ureq::Error::Status(http_status, r)) => {
                    let raw_body = r.into_string().unwrap_or_default(); let v: Value = serde_json::from_str(&raw_body).unwrap_or(Value::Null);
                    let (ecode, emsg, status_code) = (text_of(&v, "error"), text_of(&v, "message"), http_status as u64);
                    if ecode == "rejoin_denied" { device_id = format!("{device_id}-{}", mono_ms()); held_token.clear(); token.clear(); if !backoff_sleep(&out_rx, &mut fails, &status_shared, &status_is_error) { return; } continue 'outer; }
                    if was_host && !create && (status_code == 404 || matches!(ecode.as_str(), "no_such_party" | "not_found")) { set_status("Room expired \u{2014} creating a new room\u{2026}", false); create = true; token.clear(); continue 'outer; }
                    if !create && relay_idx + 1 < relay_candidates.len() && (status_code == 404 || matches!(ecode.as_str(), "no_such_party" | "not_found")) {
                        relay_idx += 1;
                        base = relay_candidates[relay_idx].clone();
                        if let Ok(mut active) = active_relay.write() { *active = base.clone(); }
                        set_status(&format!("Room not found on that relay \u{2014} trying {}\u{2026}", base.trim_start_matches("https://").trim_start_matches("http://")), false);
                        token.clear();
                        continue 'outer;
                    }
                    if status_code == 429 || (500..=599).contains(&status_code) { if !backoff_sleep(&out_rx, &mut fails, &status_shared, &status_is_error) { return; } continue 'outer; }
                    let human = if !ecode.is_empty() || !emsg.is_empty() { party_words(&ecode, &emsg) } else if status_code == 404 { "No party with that code on this server. Verify the code and Relay Server URL".into() } else if status_code == 409 { "That party is full (max 5 devices)".into() } else { format!("Relay rejected request (HTTP {status_code}): {}", raw_body.chars().take(120).collect::<String>()) };
                    set_status(&human, true); return;
                }
                Err(e) => { if fails >= 2 { set_status(&format!("Could not reach relay ({base}): {e}"), true); return; } if !backoff_sleep(&out_rx, &mut fails, &status_shared, &status_is_error) { return; } continue 'outer; }
            }
        }
        let started = Instant::now();
        let end = run_session(&base, &code, &token, &mut snap, &shared, &members_shared, &status_shared, &status_is_error, &guest_control, &offset, &out_rx);
        if started.elapsed() > Duration::from_secs(120) { fails = 0; }
        match end {
            End::Done(msg) => { set_status(&msg.unwrap_or_else(|| "Left the room".to_string()), false); return; }
            End::Refused(msg) => { set_status(&msg, true); token.clear(); return; }
            End::Dropped(_) => { create = false; if fails >= 2 { token.clear(); } if !backoff_sleep(&out_rx, &mut fails, &status_shared, &status_is_error) { return; } }
        }
    }
}
fn backoff_sleep(out_rx: &Receiver<OutMsg>, fails: &mut u32, status_shared: &Arc<RwLock<String>>, status_is_error: &Arc<AtomicBool>) -> bool {
    *fails += 1; if *fails > 8 { status_is_error.store(true, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = "Lost the connection to the party".into(); } return false; }
    status_is_error.store(false, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = "Reconnecting to the party\u{2026}".into(); }
    let until = Instant::now() + Duration::from_secs((1u64 << (*fails - 1).min(4)).min(15));
    while Instant::now() < until { match out_rx.try_recv() { Ok(OutMsg::Leave) => return false, Ok(OutMsg::Text(_)) => {} Err(_) => thread::sleep(Duration::from_millis(100)) } } true
}
#[allow(clippy::too_many_arguments)]
fn run_session(base: &str, code: &str, token: &str, snap: &mut PartySnap, shared: &Arc<RwLock<ListenRoomState>>, members_shared: &Arc<RwLock<Vec<String>>>, status_shared: &Arc<RwLock<String>>, status_is_error: &Arc<AtomicBool>, guest_control: &Arc<AtomicBool>, offset: &Arc<AtomicI64>, out_rx: &Receiver<OutMsg>) -> End {
    use tungstenite::client::{connect_with_config, ClientRequestBuilder}; use tungstenite::protocol::{Message, WebSocketConfig};
    let uri = match format!("{}/ws/parties/{}", ws_url(base), code).parse::<tungstenite::http::Uri>() { Ok(u) => u, Err(e) => return End::Dropped(e.to_string()) };
    let req = ClientRequestBuilder::new(uri).with_header("Authorization", format!("Bearer {token}")).with_header("User-Agent", "ReChord-PC/1.0.0");
    let (mut ws, _) = match connect_with_config(req, Some(WebSocketConfig::default()), 3) { Ok(v) => v, Err(e) => return End::Dropped(e.to_string()) };
    { use tungstenite::stream::MaybeTlsStream; match ws.get_mut() { MaybeTlsStream::Plain(s) => { let _ = s.set_read_timeout(Some(Duration::from_millis(150))); } MaybeTlsStream::NativeTls(s) => { let _ = s.get_ref().set_read_timeout(Some(Duration::from_millis(150))); } _ => {} } }
    let mut samples: VecDeque<(i64, i64, i64)> = VecDeque::new();
    let (mut bursts_left, mut next_burst, mut next_beat, mut last_rx) = (4u32, Instant::now(), Instant::now() + Duration::from_secs(15), Instant::now());
    loop {
        loop { match out_rx.try_recv() { Ok(OutMsg::Text(t)) => if ws.send(Message::text(t)).is_err() { return End::Dropped("send failed".into()); }, Ok(OutMsg::Leave) => { rest_leave(base, code, token); let _ = ws.close(None); return End::Done(None); } Err(_) => break } }
        let now = Instant::now();
        if bursts_left > 0 && now >= next_burst { bursts_left -= 1; next_burst = now + Duration::from_millis(300); let _ = ws.send(Message::text(json!({ "type": "ping", "clientMs": mono_ms() }).to_string())); }
        if now >= next_beat { if last_rx.elapsed() > Duration::from_secs(90) { return End::Dropped("no reply from the server".into()); } next_beat = now + Duration::from_secs(15); let _ = ws.send(Message::text(json!({ "type": "ping", "clientMs": mono_ms() }).to_string())); }
        match ws.read() {
            Ok(Message::Text(t)) => { last_rx = Instant::now(); let (end_opt, need_sq) = handle_frame(&t, snap, shared, members_shared, status_shared, status_is_error, guest_control, offset, &mut samples); if need_sq { let _ = ws.send(Message::text(json!({ "type": "syncQueue" }).to_string())); } if let Some(end) = end_opt { return end; } }
            Ok(Message::Ping(p)) => { let _ = ws.send(Message::Pong(p)); }
            Ok(Message::Close(_)) => return End::Dropped("closed by server".into()),
            Ok(_) => {}
            Err(e) => if !matches!(e, tungstenite::Error::Io(ref ioe) if matches!(ioe.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted)) { return End::Dropped(e.to_string()); }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn handle_frame(raw: &str, snap: &mut PartySnap, shared: &Arc<RwLock<ListenRoomState>>, members_shared: &Arc<RwLock<Vec<String>>>, status_shared: &Arc<RwLock<String>>, status_is_error: &Arc<AtomicBool>, guest_control: &Arc<AtomicBool>, offset: &Arc<AtomicI64>, samples: &mut VecDeque<(i64, i64, i64)>) -> (Option<End>, bool) {
    let Ok(v) = serde_json::from_str::<Value>(raw) else { return (None, false); };
    match v.get("type").and_then(Value::as_str).unwrap_or_default() {
        "welcome" => { apply_snapshot(snap, shared, members_shared, guest_control, &v, offset); status_is_error.store(false, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = format!("Connected to room {}", snap.code); } }
        "state" => { let pb = v.get("playback").cloned().unwrap_or(Value::Null); if pb.is_object() { if let Ok(mut st) = shared.write() { let drift = apply_playback_to(snap, &pb, &mut st, offset); st.listener_count = snap.members.len().max(1); return (None, drift); } } }
        "queue" => { let q = v.get("queue").filter(|x| x.is_object()).unwrap_or(&v); if let Ok(mut st) = shared.write() { apply_queue_to(snap, q, &mut st); } }
        "members" => { snap.members = members_of(&v); snap.host_only = flag_of(&v, "hostOnlyControl"); guest_control.store(!snap.host_only, Ordering::Relaxed); if let Ok(mut m) = members_shared.write() { *m = snap.members.clone(); } if let Ok(mut st) = shared.write() { st.listener_count = snap.members.len(); let hn = host_name_of(&v); if !hn.is_empty() { st.host_name = hn; } } }
        "pong" => { let (client, server) = (num_of(&v, "clientMs"), num_of(&v, "serverMs")); let rtt = mono_ms() - client; if (0..30_000).contains(&rtt) { samples.push_back((server - (client + rtt / 2), rtt, mono_ms())); while samples.len() > 12 { samples.pop_front(); } if let Some(best) = samples.iter().filter(|(_, _, at)| mono_ms() - at < 120_000).min_by_key(|s| s.1) { offset.store(best.0, Ordering::Relaxed); } } }
        "error" => { let (ecode, emsg) = (text_of(&v, "error"), text_of(&v, "message")); if matches!(ecode.as_str(), "bad_token" | "unauthorized" | "no_such_party") { return (Some(End::Dropped(format!("error {ecode}"))), false); } if ecode == "host_only" { status_is_error.store(false, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = "Only the host can control the music".into(); } return (None, false); } status_is_error.store(true, Ordering::Relaxed); if let Ok(mut s) = status_shared.write() { *s = party_words(&ecode, &emsg); } }
        "bye" => { let (reason, msg) = (text_of(&v, "reason"), text_of(&v, "message")); return (Some(End::Done(Some(if reason == "kicked" && !msg.is_empty() { msg } else { "You're out of the party".to_string() }))), false); }
        _ => {}
    }
    (None, false)
}
