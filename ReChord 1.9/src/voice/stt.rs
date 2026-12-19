//! One-shot speech recognition using the Windows speech stack (WinRT SAPI).
//!
//! The recognizer is opened on demand for a single utterance, using the
//! Dictation topic constraint (free text, so "search for X" works). The
//! resulting text feeds the same grammar as typed commands.

#[cfg(windows)]
pub fn listen_once() -> Result<String, String> {
    use windows::core::HSTRING;
    use windows::Media::SpeechRecognition::{SpeechRecognitionScenario, SpeechRecognitionTopicConstraint, SpeechRecognizer};

    let recognizer = SpeechRecognizer::new().map_err(|e| e.to_string())?;
    let constraint = SpeechRecognitionTopicConstraint::Create(
        SpeechRecognitionScenario::Dictation,
        &HSTRING::from("ReChord voice commands"),
    )
    .map_err(|e| e.to_string())?;
    recognizer
        .Constraints()
        .map_err(|e| e.to_string())?
        .Append(&constraint)
        .map_err(|e| e.to_string())?;
    let compilation = recognizer
        .CompileConstraintsAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let status = compilation.Status().map_err(|e| e.to_string())?;
    if status.0 != 0 {
        return Err(format!(
            "Speech recognition unavailable (status {}). Install a speech language pack in Windows Settings > Time & Language > Speech.",
            status.0
        ));
    }
    let result = recognizer
        .RecognizeAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let status = result.Status().map_err(|e| e.to_string())?;
    if status.0 != 0 {
        return Err(format!("Speech recognition failed (status {}).", status.0));
    }
    let text = result.Text().map_err(|e| e.to_string())?.to_string();
    if text.trim().is_empty() { Err("Nothing was heard.".into()) } else { Ok(text) }
}

#[cfg(not(windows))]
pub fn listen_once() -> Result<String, String> {
    Err("Speech recognition needs Windows.".into())
}
