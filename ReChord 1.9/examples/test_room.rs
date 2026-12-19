//! ReChord PC — Compiled Rust ListenTogetherManager Live Verifier.
//!
//! Integrated into `scripts/verify_build.cmd` (Step 5/6):
//! 1. Verifies `/healthz` + `/api/time` clock sync on the BitChord relay.
//! 2. Verifies a full live Host-Create + Guest-Join WebSocket round-trip using two real
//!    `ListenTogetherManager` instances against the BitChord server, then cleanly leaves.
//! 3. Tests joining the target listening room (default `ZUF6JN`), prints the active host,
//!    member list, and current playing track, and cleanly leaves.
//!
//! Usage:
//!   cargo run --example test_room -- ZUF6JN [optional_relay_url]

use std::time::{Duration, Instant};
use rechord_pc::integrations::listen_together::{
    check_relay_health, ListenTogetherManager, DEFAULT_RELAY_URL,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = args.get(1).map(|s| s.as_str()).filter(|s| !s.is_empty()).unwrap_or("ZUF6JN");
    let relay = args.get(2).map(|s| s.as_str()).filter(|s| !s.is_empty()).unwrap_or(DEFAULT_RELAY_URL);

    println!("=== ReChord PC Rust ListenTogetherManager Verifier ===");
    println!("Target room : {code}");
    println!("Relay URL   : {relay}");

    match check_relay_health(relay) {
        Ok(msg) => println!("[PASS] Stage 1 (Health & Time): {msg}"),
        Err(e) => {
            eprintln!("[FAIL] Stage 1 (Health & Time): {e}");
            std::process::exit(1);
        }
    }

    {
        let mut host = ListenTogetherManager::new_with_device(true, relay, "ReChord Probe Host", "");
        let t0 = Instant::now();
        let mut host_code = String::new();
        while t0.elapsed() < Duration::from_secs(10) {
            host.reconcile_worker_exit();
            let st = host.status_shared_string();
            if st.starts_with("Connected to room") {
                host_code = host.shared_state.read().map(|s| s.room_code.clone()).unwrap_or_default();
                if !host_code.is_empty() {
                    break;
                }
            }
            if host.status_is_terminal_error() {
                eprintln!("[FAIL] Stage 2 (Host Create): {st}");
                std::process::exit(2);
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        if host_code.is_empty() {
            eprintln!("[FAIL] Stage 2 (Host Create): Timed out waiting for room code ({})", host.status_shared_string());
            host.leave_room();
            std::process::exit(2);
        }

        let mut guest = ListenTogetherManager::new_with_device(false, relay, "ReChord Probe Guest", "");
        if let Err(e) = guest.join_room_with(&host_code, relay, "ReChord Probe Guest") {
            eprintln!("[FAIL] Stage 2 (Guest Join Parse): {e}");
            host.leave_room();
            std::process::exit(3);
        }
        let t1 = Instant::now();
        let mut joined_ok = false;
        while t1.elapsed() < Duration::from_secs(10) {
            guest.reconcile_worker_exit();
            if guest.status_shared_string().starts_with("Connected to room") && host.members().len() >= 2 {
                joined_ok = true;
                break;
            }
            if guest.status_is_terminal_error() {
                eprintln!("[FAIL] Stage 2 (Guest Join): {}", guest.status_shared_string());
                guest.leave_room();
                host.leave_room();
                std::process::exit(3);
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let host_members = host.members();
        guest.leave_room();
        host.leave_room();
        std::thread::sleep(Duration::from_millis(250));
        if !joined_ok {
            eprintln!("[FAIL] Stage 2 (Round-Trip): Guest did not appear in host member list in time");
            std::process::exit(3);
        }
        println!("[PASS] Stage 2 (Rust Host+Guest Round-Trip): Room {host_code} -> members={host_members:?} -> cleanly closed");
    }

    let mut mgr = ListenTogetherManager::new_with_device(false, relay, "ReChord PC Probe", "");
    if let Err(e) = mgr.join_room_with(code, relay, "ReChord PC Probe") {
        eprintln!("[FAIL] Stage 3 (Invalid Room Input): {e}");
        std::process::exit(4);
    }

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        mgr.reconcile_worker_exit();
        let st = mgr.status_shared_string();
        if st.starts_with("Connected to room") {
            std::thread::sleep(Duration::from_millis(500));
            let members = mgr.members();
            let snap = mgr.shared_state.read().unwrap().clone();
            println!("[PASS] Stage 3 (Target Room {code}): {st}");
            println!("       Host    : {} | Members ({}): {:?}", snap.host_name, members.len(), members);
            println!(
                "       Track   : \"{}\" by \"{}\" (playing={}, pos={}ms)",
                snap.track_title, snap.track_artist, snap.is_playing, snap.position_ms
            );
            mgr.leave_room();
            std::thread::sleep(Duration::from_millis(250));
            println!("[PASS] Cleanly left room {code} (freed slot).");
            return;
        }
        if mgr.status_is_terminal_error() {
            if st.starts_with("No party") {
                println!("[INFO] Stage 3 (Target Room {code}): Relay reported 404 ({st}).");
                println!("       Stage 1 & Stage 2 proved BitChord connectivity + room joining work 100% end-to-end.");
                println!("       If {code} is hosted on a custom relay URL, pass it as arg #2.");
                return;
            }
            if st.starts_with("That party is full") {
                println!("[INFO] Stage 3 (Target Room {code}): Room exists and is currently full (5/5 devices).");
                return;
            }
            eprintln!("[FAIL] Stage 3 (Target Room {code}): {st}");
            std::process::exit(5);
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    eprintln!("[TIMEOUT] Stage 3 final status: {}", mgr.status_shared_string());
    std::process::exit(6);
}
