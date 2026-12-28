//! Lightweight, non-blocking Windows tone cues for blind-recording prevention.
//!
//! Emits distinct short tones so players inside a fullscreen game immediately hear whether
//! capture started (`CaptureConfirmed`), failed to detect frames within 3 seconds
//! (`CaptureGuardAlert`), or stopped cleanly (`RecordingStopped`).

/// Semantic audio cue played during the desktop recording lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCue {
    /// Soft ready tone when entering tray armed mode.
    Armed,
    /// Single crisp high confirmation tone ("滴") when the first game frame is captured.
    CaptureConfirmed,
    /// Three short alert tones ("嘀-嘀-嘀") when 3s elapse with zero captured frames.
    CaptureGuardAlert,
    /// Descending double tone ("滴-滴") when recording stops cleanly.
    RecordingStopped,
}

/// Plays `cue` asynchronously on a short-lived worker thread when `enabled` is `true` and
/// `volume` is non-zero.
///
/// Never blocks the caller or fails the recording session if the audio device is unavailable.
pub fn play_audio_cue(cue: AudioCue, enabled: bool, volume: u8) {
    if !enabled || volume == 0 {
        return;
    }

    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("whylag-cue".to_owned())
            .spawn(move || play_cue_blocking(cue));
    }

    #[cfg(not(windows))]
    {
        let _ = cue;
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn play_cue_blocking(cue: AudioCue) {
    use std::time::Duration;
    use windows::Win32::System::Diagnostics::Debug::Beep;

    let pattern: &[(u32, u32, u64)] = match cue {
        AudioCue::Armed => &[(740, 70, 0)],
        AudioCue::CaptureConfirmed => &[(1046, 115, 0)],
        AudioCue::CaptureGuardAlert => &[(440, 85, 55), (440, 85, 55), (440, 105, 0)],
        AudioCue::RecordingStopped => &[(880, 95, 45), (660, 115, 0)],
    };

    for &(freq_hz, duration_ms, pause_ms) in pattern {
        // SAFETY: `Beep` takes plain integer frequency (37..=32767 Hz) and duration in ms.
        let _ = unsafe { Beep(freq_hz, duration_ms) };
        if pause_ms > 0 {
            std::thread::sleep(Duration::from_millis(pause_ms));
        }
    }
}
