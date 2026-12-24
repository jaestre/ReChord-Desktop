use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Instant;
use crossbeam_channel::{unbounded, Receiver, Sender};
use crate::audio::peq::SharedPeqConfig;
use crate::audio::telemetry::{PipelineSnapshot, SharedTelemetry};
use crate::library::TrackEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode { Off, All, One }
impl RepeatMode {
    pub fn cycle(self) -> Self { match self { Self::Off => Self::All, Self::All => Self::One, Self::One => Self::Off } }
    pub fn label(self) -> &'static str { match self { Self::Off => "Repeat: Off", Self::All => "Repeat: All", Self::One => "Repeat: One" } }
}
/// Songs kept unique before a Shuffle repeat is allowed.
pub const SMART_SHUFFLE_NON_REPEAT_WINDOW: usize = 100;
/// Queues larger than this shuffle off the UI thread.
pub const SMART_SHUFFLE_ASYNC_THRESHOLD: usize = 500;

fn shuffle_key(t: &TrackEntry) -> String {
    format!(
        "{}::{}",
        t.artist.trim().to_lowercase(),
        t.title.trim().to_lowercase()
    )
}

/// Deterministic, non-repeating shuffle that keeps the current track at `cur`.
pub fn compute_smart_shuffled_queue(
    queue: &[TrackEntry],
    cur: usize,
    history: &[String],
    seed: u64,
) -> Vec<TrackEntry> {
    if queue.is_empty() {
        return Vec::new();
    }
    let cur = cur.min(queue.len() - 1);
    let mut state = seed | 1;
    let mut rnd = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut pool: Vec<usize> = (0..queue.len()).filter(|&i| i != cur).collect();
    for i in (1..pool.len()).rev() {
        let j = (rnd() as usize) % (i + 1);
        pool.swap(i, j);
    }
    let mut out: Vec<Option<TrackEntry>> = vec![None; queue.len()];
    out[cur] = Some(queue[cur].clone());
    let mut window: std::collections::VecDeque<String> = history
        .iter()
        .rev()
        .take(SMART_SHUFFLE_NON_REPEAT_WINDOW)
        .cloned()
        .collect();
    for (pos, slot) in out.iter_mut().enumerate() {
        if pos == cur {
            window.push_back(shuffle_key(&queue[cur]));
            if window.len() > SMART_SHUFFLE_NON_REPEAT_WINDOW {
                window.pop_front();
            }
            continue;
        }
        let mut pick = 0usize;
        for (k, &qi) in pool.iter().enumerate() {
            if !window.contains(&shuffle_key(&queue[qi])) {
                pick = k;
                break;
            }
        }
        let qi = pool.remove(pick);
        *slot = Some(queue[qi].clone());
        window.push_back(shuffle_key(&queue[qi]));
        if window.len() > SMART_SHUFFLE_NON_REPEAT_WINDOW {
            window.pop_front();
        }
    }
    out.into_iter().map(|t| t.expect("smart shuffle filled every slot")).collect()
}

#[derive(Debug, Clone)]
pub enum PlaybackEvent { TrackChanged(TrackEntry), NeedsStreamResolve { queue_index: usize, track: TrackEntry }, PlaybackError(String), QueueEnded }

pub struct PlayerController {
    pub queue: Vec<TrackEntry>, pub current_index: Option<usize>, pub is_playing: bool, pub shuffle: bool, pub repeat: RepeatMode,
    pub recent_shuffle_history: Vec<String>, pub pre_shuffle_queue: Option<Vec<TrackEntry>>, smart_shuffle_order: bool,
    pub volume_01: f32, pub active_device_id: Option<String>, pub prefer_exclusive: bool, pub release_exclusive_on_pause: bool,
    pub lead_in_silence_ms: u32, pub dsd_transition_mode: crate::audio::dsd::DsdTransitionMode, pub dsd_lpf_cutoff: crate::audio::dsd::DsdLowPassCutoff, pub dsd_gain_db: crate::audio::dsd::DsdGainDb, pub dsp_intersample_headroom_3db: bool, pub last_error: Option<String>, pub telemetry: SharedTelemetry, pub shared_peq: SharedPeqConfig,
    volume_bits: Arc<AtomicU32>, played_ms: Arc<AtomicU64>, duration_ms: Arc<AtomicU64>, track_finished_flag: Arc<AtomicBool>, stop_flag: Arc<AtomicBool>,
    stream_ctrl_tx: Option<Sender<crate::audio::wasapi_engine::StreamControlMsg>>,
    #[cfg(not(windows))] sim_last_tick: Instant,
    worker_handle: Option<thread::JoinHandle<()>>,
    pub events_rx: Receiver<PlaybackEvent>, events_tx: Sender<PlaybackEvent>,
}

impl PlayerController {
    pub fn new(shared_peq: SharedPeqConfig) -> Self {
        let (events_tx, events_rx) = unbounded();
        Self {
            queue: Vec::new(), current_index: None, is_playing: false, shuffle: false, repeat: RepeatMode::Off, volume_01: 0.70,
            recent_shuffle_history: Vec::new(), pre_shuffle_queue: None, smart_shuffle_order: false,
            active_device_id: None, prefer_exclusive: true, release_exclusive_on_pause: true, lead_in_silence_ms: 400, dsd_transition_mode: crate::audio::dsd::DsdTransitionMode::HybridSmart, dsd_lpf_cutoff: crate::audio::dsd::DsdLowPassCutoff::Hz30k, dsd_gain_db: crate::audio::dsd::DsdGainDb::Db6, dsp_intersample_headroom_3db: false, last_error: None,
            telemetry: Arc::new(RwLock::new(PipelineSnapshot::default())), shared_peq,
            volume_bits: Arc::new(AtomicU32::new(0.70_f32.to_bits())), played_ms: Arc::new(AtomicU64::new(0)), duration_ms: Arc::new(AtomicU64::new(0)),
            track_finished_flag: Arc::new(AtomicBool::new(false)), stop_flag: Arc::new(AtomicBool::new(false)),
            stream_ctrl_tx: None,
            #[cfg(not(windows))] sim_last_tick: Instant::now(),
            worker_handle: None, events_rx, events_tx,
        }
    }
    pub fn current_track(&self) -> Option<&TrackEntry> { self.current_index.and_then(|i| self.queue.get(i)) }
    pub fn position_ms(&self) -> u64 { self.played_ms.load(Ordering::Relaxed) }
    pub fn duration_ms(&self) -> u64 { let hw = self.duration_ms.load(Ordering::Relaxed); if hw > 0 { hw } else { self.current_track().map(|t| (t.duration_secs * 1000.0) as u64).unwrap_or(0) } }
    pub fn progress_01(&self) -> f32 { let dur = self.duration_ms(); if dur == 0 { 0.0 } else { (self.position_ms() as f32 / dur as f32).clamp(0.0, 1.0) } }
    pub fn set_volume(&mut self, vol_01: f32) { self.volume_01 = vol_01.clamp(0.0, 1.0); self.volume_bits.store(self.volume_01.to_bits(), Ordering::Relaxed); }
    pub fn play_queue(&mut self, tracks: Vec<TrackEntry>, start_index: usize) { if tracks.is_empty() { return; } let idx = start_index.min(tracks.len() - 1); self.queue = tracks; self.play_index(idx); }
    pub fn enqueue_next(&mut self, track: TrackEntry) { if let Some(cur) = self.current_index { self.queue.insert((cur + 1).min(self.queue.len()), track); } else { self.queue.push(track); self.play_index(0); } }
    pub fn enqueue_back(&mut self, track: TrackEntry) { let was_empty = self.queue.is_empty(); self.queue.push(track); if was_empty { self.play_index(0); } }
    pub fn update_resolved_track(&mut self, queue_index: usize, requested_id: &str, resolved_track: TrackEntry, autoplay_if_current: bool) {
        // Ignore a late resolution if the queue slot has since been replaced.
        if queue_index < self.queue.len() && self.queue[queue_index].id == requested_id {
            self.queue[queue_index] = resolved_track;
            if autoplay_if_current && self.current_index == Some(queue_index) { self.play_index(queue_index); }
        }
    }
    pub fn play_index(&mut self, index: usize) {
        if index >= self.queue.len() { return; }
        self.stop_worker();
        self.current_index = Some(index); self.is_playing = true; self.last_error = None;
        self.track_finished_flag.store(false, Ordering::Relaxed); self.played_ms.store(0, Ordering::Relaxed);
        let track = self.queue[index].clone();
        self.duration_ms.store((track.duration_secs * 1000.0) as u64, Ordering::Relaxed);
        let _ = self.events_tx.send(PlaybackEvent::TrackChanged(track.clone()));
        let needs_resolve = track.file_path.as_deref().map(|p| p.is_empty() || !std::path::Path::new(p).exists()).unwrap_or(true);
        if needs_resolve {
            if track.youtube_video_id.is_some() || track.id.starts_with("ytm::") || track.id.starts_with("tidal::") || track.id.starts_with("qobuz::") || track.id.starts_with("deezer::") || track.id.starts_with("spotify::") {
                let _ = self.events_tx.send(PlaybackEvent::NeedsStreamResolve { queue_index: index, track });
            } else {
                self.is_playing = false;
                let msg = format!("Cannot play \"{}\" — local audio file is missing.", track.title);
                self.last_error = Some(msg.clone());
                let _ = self.events_tx.send(PlaybackEvent::PlaybackError(msg));
            }
            return;
        }
        self.start_worker_for_track(track);
    }
    pub fn stop_playback(&mut self) { self.stop_worker(); self.is_playing = false; self.played_ms.store(0, Ordering::Relaxed); if let Ok(mut snap) = self.telemetry.write() { snap.exclusive_lock_held = false; } }
    pub fn toggle_play_pause(&mut self) {
        if self.current_index.is_none() { if !self.queue.is_empty() { self.play_index(0); } return; }
        self.is_playing = !self.is_playing;
        let sent = match &self.stream_ctrl_tx {
            Some(tx) => tx.send(crate::audio::wasapi_engine::StreamControlMsg::SetPaused(!self.is_playing)).is_ok(),
            None => false,
        };
        if !sent && self.is_playing {
            if let Some(idx) = self.current_index { self.play_index(idx); }
        }
        #[cfg(not(windows))]
        {
            self.sim_last_tick = Instant::now();
            if let Ok(mut snap) = self.telemetry.write() {
                snap.exclusive_lock_held = self.is_playing && snap.backend.is_exclusive();
            }
        }
    }
    pub fn prev_track(&mut self) {
        if self.queue.is_empty() { return; }
        if self.position_ms() > 3000 { self.seek_to_fraction(0.0); return; }
        let cur = self.current_index.unwrap_or(0);
        let prev = if cur == 0 { if self.repeat == RepeatMode::All { self.queue.len() - 1 } else { 0 } } else { cur - 1 };
        self.play_index(prev);
    }
    /// Turns Shuffle ON by reordering the upcoming queue in place, keeping the
    /// current song at its index so the UI's next row is the exact next song.
    pub fn enable_smart_shuffle_sync(&mut self) {
        if self.queue.is_empty() {
            self.shuffle = true;
            return;
        }
        if self.pre_shuffle_queue.is_none() {
            self.pre_shuffle_queue = Some(self.queue.clone());
        }
        let cur = self.current_index.unwrap_or(0).min(self.queue.len() - 1);
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(42);
        self.queue = compute_smart_shuffled_queue(&self.queue, cur, &self.recent_shuffle_history, seed);
        self.current_index = Some(cur);
        self.shuffle = true;
        self.smart_shuffle_order = true;
        for t in self.queue[cur..(cur + SMART_SHUFFLE_NON_REPEAT_WINDOW).min(self.queue.len())].iter() {
            let key = shuffle_key(t);
            if let Some(pos) = self.recent_shuffle_history.iter().position(|k| *k == key) {
                self.recent_shuffle_history.remove(pos);
            }
            self.recent_shuffle_history.push(key);
        }
        while self.recent_shuffle_history.len() > SMART_SHUFFLE_NON_REPEAT_WINDOW {
            self.recent_shuffle_history.remove(0);
        }
    }

    /// Turns Shuffle OFF and restores the exact pre-shuffle order, keeping the
    /// currently playing song as the current track.
    pub fn disable_smart_shuffle_restore_order(&mut self) {
        let current_id = self.current_track().map(|t| t.id.clone());
        if let Some(original) = self.pre_shuffle_queue.take() {
            self.queue = original;
            if let Some(id) = current_id {
                if let Some(pos) = self.queue.iter().position(|t| t.id == id) {
                    self.current_index = Some(pos);
                }
            }
        }
        self.shuffle = false;
        self.smart_shuffle_order = false;
    }

    pub fn next_track(&mut self) {
        if self.queue.is_empty() { return; }
        let cur = self.current_index.unwrap_or(0);
        if self.repeat == RepeatMode::One { self.play_index(cur); return; }
        let next = if self.shuffle && !self.smart_shuffle_order && self.queue.len() > 1 {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(1);
            let mut pick = nanos % self.queue.len(); if pick == cur { pick = (cur + 1) % self.queue.len(); } pick
        } else if cur + 1 < self.queue.len() { cur + 1 }
        else if self.repeat == RepeatMode::All { 0 }
        else { self.stop_playback(); let _ = self.events_tx.send(PlaybackEvent::QueueEnded); return; };
        self.play_index(next);
    }
    pub fn seek_to_fraction(&mut self, frac_01: f32) {
        if frac_01 <= 0.005 { if let Some(cur) = self.current_index { if !self.is_playing { self.play_index(cur); return; } } }
        let dur_ms = self.duration_ms(); if dur_ms == 0 { return; }
        self.seek_to_ms((frac_01.clamp(0.0, 1.0) as f64 * dur_ms as f64) as u64);
    }
    pub fn seek_to_ms(&mut self, target_ms: u64) {
        let dur_ms = self.duration_ms(); let clamped_ms = if dur_ms > 0 { target_ms.min(dur_ms) } else { target_ms };
        self.played_ms.store(clamped_ms, Ordering::Relaxed);
        if let Some(ref tx) = self.stream_ctrl_tx { let _ = tx.send(crate::audio::wasapi_engine::StreamControlMsg::SeekSecs(clamped_ms as f64 / 1000.0)); }
    }
    pub fn poll_frame(&mut self) {
        #[cfg(not(windows))] {
            let now = Instant::now(); let dt = now.duration_since(self.sim_last_tick); self.sim_last_tick = now;
            if self.is_playing && self.current_index.is_some() && self.worker_handle.is_none() {
                let dur = self.duration_ms().max(1); let next_ms = self.played_ms.load(Ordering::Relaxed) + dt.as_millis() as u64;
                if next_ms >= dur { self.track_finished_flag.store(true, Ordering::Relaxed); } else { self.played_ms.store(next_ms, Ordering::Relaxed); }
            }
        }
        if self.track_finished_flag.swap(false, Ordering::Relaxed) { self.next_track(); }
    }
    pub fn switch_output_device(&mut self, device_id: Option<String>, prefer_exclusive: bool) {
        self.active_device_id = device_id; self.prefer_exclusive = prefer_exclusive;
        let saved_frac = self.progress_01(); let was_playing = self.is_playing;
        if let Some(idx) = self.current_index { self.play_index(idx); if saved_frac > 0.01 { self.seek_to_fraction(saved_frac); } if !was_playing { self.toggle_play_pause(); } }
    }
    fn stop_worker(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(tx) = self.stream_ctrl_tx.take() { let _ = tx.send(crate::audio::wasapi_engine::StreamControlMsg::Stop); }
        if let Some(h) = self.worker_handle.take() { let _ = h.join(); }
        self.stop_flag.store(false, Ordering::Relaxed);
    }
    fn start_worker_for_track(&mut self, track: TrackEntry) {
        #[cfg(windows)] {
            let Some(path) = track.file_path.clone() else {
                self.is_playing = false; let msg = "Track has no local audio file yet.".to_string(); self.last_error = Some(msg.clone());
                let _ = self.events_tx.send(PlaybackEvent::PlaybackError(msg)); return;
            };
            let (ctrl_tx, ctrl_rx) = unbounded(); self.stream_ctrl_tx = Some(ctrl_tx);
            let (dev_id, prefer_excl, release_on_pause, lead_in) = (self.active_device_id.clone(), self.prefer_exclusive, self.release_exclusive_on_pause, self.lead_in_silence_ms);
            let dsd_cfg = crate::audio::dsd::DsdPlaybackConfig { mode: self.dsd_transition_mode, cutoff: self.dsd_lpf_cutoff, gain: self.dsd_gain_db, headroom_3db: self.dsp_intersample_headroom_3db };
            let (peq, tel, vol, played, dur, stop, finished, ev_tx, src_label) = (Arc::clone(&self.shared_peq), Arc::clone(&self.telemetry), Arc::clone(&self.volume_bits), Arc::clone(&self.played_ms), Arc::clone(&self.duration_ms), Arc::clone(&self.stop_flag), Arc::clone(&self.track_finished_flag), self.events_tx.clone(), track.source_label.clone());
            self.worker_handle = Some(thread::spawn(move || {
                match crate::audio::wasapi_engine::play_file_wasapi_controlled_with_dsd(&PathBuf::from(path), &src_label, dev_id.as_deref(), prefer_excl, release_on_pause, lead_in, dsd_cfg, peq, tel, vol, played, dur, &ctrl_rx, &stop) {
                    Ok(true) => finished.store(true, Ordering::Relaxed),
                    Ok(false) => {}
                    Err(e) => { let _ = ev_tx.send(PlaybackEvent::PlaybackError(e.to_string())); }
                }
            }));
        }
        #[cfg(not(windows))] {
            let Some(path) = track.file_path.clone() else {
                self.is_playing = false;
                let msg = "Track has no local audio file yet.".to_string();
                self.last_error = Some(msg.clone());
                let _ = self.events_tx.send(PlaybackEvent::PlaybackError(msg));
                return;
            };
            let (ctrl_tx, ctrl_rx) = unbounded();
            self.stream_ctrl_tx = Some(ctrl_tx);
            let (dev_id, prefer_excl, release_on_pause, lead_in) = (
                self.active_device_id.clone(),
                self.prefer_exclusive,
                self.release_exclusive_on_pause,
                self.lead_in_silence_ms,
            );
            let (peq, tel, vol, played, dur, stop, finished, ev_tx, src_label) = (
                Arc::clone(&self.shared_peq),
                Arc::clone(&self.telemetry),
                Arc::clone(&self.volume_bits),
                Arc::clone(&self.played_ms),
                Arc::clone(&self.duration_ms),
                Arc::clone(&self.stop_flag),
                Arc::clone(&self.track_finished_flag),
                self.events_tx.clone(),
                track.source_label.clone(),
            );
            let dsd_cfg = crate::audio::dsd::DsdPlaybackConfig { mode: self.dsd_transition_mode, cutoff: self.dsd_lpf_cutoff, gain: self.dsd_gain_db, headroom_3db: self.dsp_intersample_headroom_3db };
            self.sim_last_tick = Instant::now();
            self.worker_handle = Some(thread::spawn(move || {
                match crate::audio::macos_engine::play_file_macos_coreaudio_controlled_with_dsd(
                    &PathBuf::from(path),
                    &src_label,
                    dev_id.as_deref(),
                    prefer_excl,
                    release_on_pause,
                    lead_in,
                    dsd_cfg,
                    peq,
                    tel,
                    vol,
                    played,
                    dur,
                    &ctrl_rx,
                    &stop,
                ) {
                    Ok(true) => finished.store(true, Ordering::Relaxed),
                    Ok(false) => {}
                    Err(e) => { let _ = ev_tx.send(PlaybackEvent::PlaybackError(e.to_string())); }
                }
            }));
        }
    }
}
impl Drop for PlayerController { fn drop(&mut self) { self.stop_worker(); } }
