//! Spoken feedback for voice commands.
//!
//! Included in build 1.07b (`--features tts`); 1.07a compiles the no-op below.
//! Uses the Windows speech synthesizer through the system mixer, so it can be
//! inaudible while the app holds a WASAPI Exclusive lock on the DAC.

#[cfg(all(windows, feature = "tts"))]
pub fn speak(text: &str) {
    let text = text.to_string();
    std::thread::spawn(move || {
        use windows::core::HSTRING;
        use windows::Media::Core::MediaSource;
        use windows::Media::Playback::MediaPlayer;
        use windows::Media::SpeechSynthesis::SpeechSynthesizer;
        let res = (|| -> windows::core::Result<()> {
            let synth = SpeechSynthesizer::new()?;
            let stream = synth.SynthesizeTextToStreamAsync(&HSTRING::from(text.as_str()))?.get()?;
            let player = MediaPlayer::new()?;
            let source = MediaSource::CreateFromStream(&stream, &HSTRING::from("audio/wav"))?;
            player.SetSource(&source)?;
            player.Play()?;
            // Keep the player alive while the clip plays (rough speech estimate).
            std::thread::sleep(std::time::Duration::from_millis((text.chars().count() as u64 * 70).clamp(900, 9000)));
            let _ = player.Pause();
            Ok(())
        })();
        let _ = res;
    });
}

#[cfg(not(all(windows, feature = "tts")))]
pub fn speak(_text: &str) {}
