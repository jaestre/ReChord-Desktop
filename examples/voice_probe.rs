//! Headless probe for the voice stack.
//!
//! `cargo run --example voice_probe -- listen`  -> one-shot speech recognition
//! `cargo run --example voice_probe -- speak`   -> speak a test phrase (1.07b)
//! `cargo run --example voice_probe -- parse "next song"` -> grammar only

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("listen") => {
            for attempt in 1..=24 {
                println!("LISTENING (attempt {attempt})...");
                match rechord_pc::voice::stt::listen_once() {
                    Ok(text) => {
                        println!("HEARD: {text}");
                        println!("PARSED: {:?}", rechord_pc::voice::parse_voice_command(&text));
                        return;
                    }
                    Err(e) => println!("attempt {attempt}: {e}"),
                }
            }
            println!("No speech captured.");
        }
        Some("speak") => {
            rechord_pc::voice::tts::speak("Hello from ReChord. Voice feedback is working.");
            println!("SPEAK REQUESTED (waiting for the clip)");
            std::thread::sleep(std::time::Duration::from_secs(4));
        }
        Some("parse") => {
            let text = args.collect::<Vec<_>>().join(" ");
            println!("PARSED: {:?}", rechord_pc::voice::parse_voice_command(&text));
        }
        _ => println!("usage: voice_probe listen | speak | parse <sentence>"),
    }
}
