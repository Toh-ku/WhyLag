//! High-resolution monotonic clock backed by Windows `QueryPerformanceCounter` (QPC).

use std::num::NonZeroU64;

use whylag_schema::QpcTick;

use crate::error::CollectorError;

/// Monotonic `QPC` clock shared across all collector layers (`L1`–`L4`).
#[derive(Debug, Clone, Copy)]
pub struct QpcClock {
    frequency_hz: NonZeroU64,
}

impl QpcClock {
    /// Initializes the `QPC` clock by querying `QueryPerformanceFrequency`.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Win32`] if `QueryPerformanceFrequency` fails or returns `<= 0`,
    /// or [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn new() -> Result<Self, CollectorError> {
        use windows::Win32::System::Performance::QueryPerformanceFrequency;

        let mut freq: i64 = 0;
        // SAFETY: `freq` is a valid, aligned stack local out-pointer for the duration of the call.
        unsafe { QueryPerformanceFrequency(&raw mut freq) }.map_err(|e| CollectorError::Win32 {
            api: "QueryPerformanceFrequency",
            message: e.to_string(),
        })?;

        let raw_freq = u64::try_from(freq).map_err(|_| CollectorError::Win32 {
            api: "QueryPerformanceFrequency",
            message: format!("non-positive QPC frequency: {freq}"),
        })?;

        let frequency_hz = NonZeroU64::new(raw_freq).ok_or_else(|| CollectorError::Win32 {
            api: "QueryPerformanceFrequency",
            message: "QPC frequency reported as zero".to_owned(),
        })?;

        Ok(Self { frequency_hz })
    }

    /// Initializes the `QPC` clock (unsupported on non-Windows targets).
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
    #[cfg(not(windows))]
    pub fn new() -> Result<Self, CollectorError> {
        Err(CollectorError::UnsupportedPlatform)
    }

    /// Returns the host `QPC` frequency in ticks per second.
    #[must_use]
    pub const fn frequency_hz(&self) -> NonZeroU64 {
        self.frequency_hz
    }

    /// Samples the current monotonic `QPC` tick count.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::Win32`] if `QueryPerformanceCounter` fails.
    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn now(&self) -> Result<QpcTick, CollectorError> {
        use windows::Win32::System::Performance::QueryPerformanceCounter;

        let mut counter: i64 = 0;
        // SAFETY: `counter` is a valid, aligned stack local out-pointer for the duration of the call.
        unsafe { QueryPerformanceCounter(&raw mut counter) }.map_err(|e| {
            CollectorError::Win32 {
                api: "QueryPerformanceCounter",
                message: e.to_string(),
            }
        })?;

        let raw = u64::try_from(counter).map_err(|_| CollectorError::Win32 {
            api: "QueryPerformanceCounter",
            message: format!("negative QPC counter: {counter}"),
        })?;

        Ok(QpcTick::new(raw))
    }

    /// Samples the current monotonic `QPC` tick count (unsupported on non-Windows targets).
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
    #[cfg(not(windows))]
    pub fn now(&self) -> Result<QpcTick, CollectorError> {
        Err(CollectorError::UnsupportedPlatform)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn qpc_clock_is_monotonic_and_non_zero_frequency() {
        let clock = QpcClock::new().expect("QPC frequency available on Windows");
        assert!(clock.frequency_hz().get() > 0);
        let t1 = clock.now().expect("first tick");
        let t2 = clock.now().expect("second tick");
        assert!(t2.raw() >= t1.raw());
    }
}
