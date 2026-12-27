//! Windows-specific telemetry collector for `WhyLag`.
//!
//! Integrates Intel `PresentMon` SDK v2 alongside native Windows supplemental collectors
//! (PDH, `NtQuerySystemInformation`, and lightweight kernel ETW).

use whylag_schema as _;
