//! Voice-command grammar (v1.07).
//!
//! Turns recognized speech - or the same sentence typed - into player actions.
//! Speech-to-text is deliberately not baked in here: the grammar is pure and
//! testable, and any engine (Windows SAPI, Whisper, a cloud service) can feed
//! it. The UI currently offers the typed form plus a microphone affordance.

pub mod stt;
pub mod tts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceAction {
    PlayPause,
    NextTrack,
    PrevTrack,
    Stop,
    VolumeUp,
    VolumeDown,
    Mute,
    ToggleShuffle,
    CycleRepeat,
    Like,
    /// Lower-case tab name: home, library, search, explore, settings, eq, queue, lyrics.
    OpenTab(&'static str),
    Search(String),
    AddToQueue(String),
    Unrecognized,
}

/// Parses one command sentence. Wake words and politeness are stripped first.
pub fn parse_voice_command(input: &str) -> VoiceAction {
    let mut text = input.trim().to_lowercase();
    // "Hey ReChord" is the wake phrase (the home-device equivalent of
    // "Hey Google"): strip it however the recognizer punctuates it.
    let mut wake_stripped = true;
    while wake_stripped {
        wake_stripped = false;
        for wake in ["hey re chord", "hey re-chord", "hey rechord", "ok rechord", "okay rechord", "hey"] {
            if let Some(rest) = text.strip_prefix(wake) {
                text = rest.trim_start_matches([',', ' ', '.', '!']).to_string();
                wake_stripped = true;
                break;
            }
        }
    }
    let text = text.trim().to_string();
    if text.is_empty() { return VoiceAction::Unrecognized; }

    // Payload commands first: they own the rest of the sentence.
    if let Some(rest) = text.strip_prefix("search for ").or_else(|| text.strip_prefix("search ")) {
        let q = rest.trim();
        if !q.is_empty() { return VoiceAction::Search(q.to_string()); }
    }
    if let Some(rest) = text.strip_prefix("add ").and_then(|r| r.strip_suffix(" to queue")) {
        let q = rest.trim();
        if !q.is_empty() { return VoiceAction::AddToQueue(q.to_string()); }
    }
    if let Some(rest) = text.strip_prefix("play ") {
        let q = rest.trim();
        // "play next" is transport, anything else is a search request.
        if !q.is_empty() && !matches!(q, "next" | "previous" | "the next song" | "something") {
            return VoiceAction::Search(q.to_string());
        }
    }

    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["pause", "resume", "unpause"]) || text == "play" { return VoiceAction::PlayPause; }
    if has(&["next", "skip"]) { return VoiceAction::NextTrack; }
    if has(&["previous", "last song", "go back"]) { return VoiceAction::PrevTrack; }
    if has(&["stop"]) { return VoiceAction::Stop; }
    if has(&["volume up", "louder", "turn it up"]) { return VoiceAction::VolumeUp; }
    if has(&["volume down", "quieter", "turn it down"]) { return VoiceAction::VolumeDown; }
    if has(&["mute"]) { return VoiceAction::Mute; }
    if has(&["shuffle"]) { return VoiceAction::ToggleShuffle; }
    if has(&["repeat"]) { return VoiceAction::CycleRepeat; }
    if has(&["like", "favorite", "favourite", "heart this"]) { return VoiceAction::Like; }
    let tab_words: [(&[&str], &str); 8] = [
        (&["settings", "preferences"], "settings"),
        (&["equalizer", "equaliser", "eq"], "eq"),
        (&["queue", "play queue"], "queue"),
        (&["lyrics"], "lyrics"),
        (&["media library", "library"], "library"),
        (&["search"], "search"),
        (&["explore", "browse"], "explore"),
        (&["home"], "home"),
    ];
    for (words, tab) in tab_words {
        if words.iter().any(|w| text.contains(w)) { return VoiceAction::OpenTab(tab); }
    }
    VoiceAction::Unrecognized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_and_payload_commands_parse() {
        assert_eq!(parse_voice_command("Hey ReChord, pause"), VoiceAction::PlayPause);
        assert_eq!(parse_voice_command("resume the music"), VoiceAction::PlayPause);
        assert_eq!(parse_voice_command("next song"), VoiceAction::NextTrack);
        assert_eq!(parse_voice_command("previous"), VoiceAction::PrevTrack);
        assert_eq!(parse_voice_command("turn it up"), VoiceAction::VolumeUp);
        assert_eq!(parse_voice_command("mute"), VoiceAction::Mute);
        assert_eq!(parse_voice_command("shuffle"), VoiceAction::ToggleShuffle);
        assert_eq!(parse_voice_command("search for Daft Punk"), VoiceAction::Search("daft punk".into()));
        assert_eq!(parse_voice_command("play TWICE"), VoiceAction::Search("twice".into()));
        assert_eq!(parse_voice_command("add Yes or Yes to queue"), VoiceAction::AddToQueue("yes or yes".into()));
    }

    #[test]
    fn wake_phrase_variants_are_stripped() {
        for phrase in ["Hey ReChord, next song", "hey re-chord next song", "Hey Re Chord! next song", "Okay ReChord next song"] {
            assert_eq!(parse_voice_command(phrase), VoiceAction::NextTrack, "{phrase}");
        }
    }

    #[test]
    fn navigation_commands_and_unknowns() {
        assert_eq!(parse_voice_command("open settings"), VoiceAction::OpenTab("settings"));
        assert_eq!(parse_voice_command("go to the library"), VoiceAction::OpenTab("library"));
        assert_eq!(parse_voice_command("show the queue"), VoiceAction::OpenTab("queue"));
        assert_eq!(parse_voice_command("open the equalizer"), VoiceAction::OpenTab("eq"));
        assert_eq!(parse_voice_command(" "), VoiceAction::Unrecognized);
        assert_eq!(parse_voice_command("xyzzy plugh"), VoiceAction::Unrecognized);
    }
}
