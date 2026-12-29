//! Fixture regression verification command for `whylag-cli`.
//!
//! Enables contributors, maintainers, and CI jobs to verify every
//! `<name>.whylag.jsonl.zst` + `<name>.expected.json` pair under `fixtures/`
//! with clear per-sample pass/fail reporting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use whylag_engine::analyze_archive_default;
use whylag_schema::{
    BottleneckKind, Confidence, StutterCause, TraceArchive, read_archive_from_path,
    validate_archive,
};

const ARCHIVE_SUFFIX: &str = ".whylag.jsonl.zst";
const EXPECTED_SUFFIX: &str = ".expected.json";
const MAX_FIXTURE_ARCHIVE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyFixturesArgs {
    pub dir: PathBuf,
}

#[derive(Debug, Deserialize)]
struct FixtureManifest {
    fixture: String,
    captured_at: String,
    host_summary: String,
    scenario: String,
    expected: FixtureExpectation,
}

#[derive(Debug, Deserialize)]
struct FixtureExpectation {
    primary_kind: BottleneckKind,
    primary_min_confidence: Confidence,
    #[serde(default)]
    secondary_kind: Option<BottleneckKind>,
    #[serde(default)]
    forbid_secondary: bool,
    #[serde(default)]
    frame_gen_detected: Option<bool>,
    #[serde(default)]
    expected_stutter_causes: Vec<StutterCause>,
    #[serde(default)]
    requires_qpc_aligned_kernel_etw: bool,
}

pub fn parse_verify_fixtures_args(args: &[String]) -> Result<VerifyFixturesArgs, String> {
    let mut dir: Option<PathBuf> = None;
    let mut idx = 0usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--dir" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--dir`".to_owned())?;
                dir = Some(PathBuf::from(val));
            }
            arg if arg.starts_with('-') => {
                return Err(format!("unknown `verify-fixtures` argument `{arg}`"));
            }
            pos => {
                if dir.is_some() {
                    return Err(format!("unexpected extra argument `{pos}`"));
                }
                dir = Some(PathBuf::from(pos));
            }
        }
        idx += 1;
    }

    Ok(VerifyFixturesArgs {
        dir: dir.unwrap_or_else(|| PathBuf::from("fixtures")),
    })
}

pub fn run_verify_fixtures(args: &[String]) -> Result<(), String> {
    let parsed = parse_verify_fixtures_args(args)?;
    let summary = verify_fixtures_dir(&parsed.dir)?;
    println!(
        "Fixture verification passed: {} fixture(s) verified under `{}`",
        summary.passed,
        parsed.dir.display()
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixtureRunSummary {
    pub passed: usize,
    pub failed: usize,
}

pub fn verify_fixtures_dir(root: &Path) -> Result<FixtureRunSummary, String> {
    if !root.is_dir() {
        return Err(format!(
            "fixtures directory does not exist: `{}`",
            root.display()
        ));
    }

    let mut files = Vec::new();
    collect_files_recursive(root, &mut files)?;
    files.sort();

    let mut archives: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut manifests: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();

    for path in files {
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(stem) = file_name.strip_suffix(ARCHIVE_SUFFIX) {
            archives.insert(path.with_file_name(stem), path);
        } else if let Some(stem) = file_name.strip_suffix(EXPECTED_SUFFIX) {
            manifests.insert(path.with_file_name(stem), path);
        }
    }

    if archives.is_empty() {
        return Err(format!(
            "no `{ARCHIVE_SUFFIX}` fixture archives found under `{}`",
            root.display()
        ));
    }

    let mut failures = Vec::new();
    for (key, archive_path) in &archives {
        if !manifests.contains_key(key) {
            failures.push(format!(
                "orphan archive without `{EXPECTED_SUFFIX}`: {}",
                archive_path.display()
            ));
        }
    }
    for (key, manifest_path) in &manifests {
        if !archives.contains_key(key) {
            failures.push(format!(
                "orphan manifest without `{ARCHIVE_SUFFIX}`: {}",
                manifest_path.display()
            ));
        }
    }

    let mut passed = 0usize;
    for (key, archive_path) in &archives {
        let Some(manifest_path) = manifests.get(key) else {
            continue;
        };
        let rel_label = archive_path
            .strip_prefix(root)
            .unwrap_or(archive_path)
            .display()
            .to_string();

        match verify_single_fixture(&rel_label, archive_path, manifest_path) {
            Ok(line) => {
                println!("[PASS] {line}");
                passed += 1;
            }
            Err(err) => {
                eprintln!("[FAIL] {rel_label}: {err}");
                failures.push(format!("{rel_label}: {err}"));
            }
        }
    }

    let summary = FixtureRunSummary {
        passed,
        failed: failures.len(),
    };
    if !failures.is_empty() {
        return Err(format!(
            "fixture verification failed ({} passed, {} failed)",
            summary.passed, summary.failed
        ));
    }

    Ok(summary)
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("failed to read directory `{}`: {err}", dir.display()))?;
    for entry in entries {
        let entry = entry
            .map_err(|err| format!("failed to inspect entry in `{}`: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn verify_single_fixture(
    rel_label: &str,
    archive_path: &Path,
    manifest_path: &Path,
) -> Result<String, String> {
    let archive_size = fs::metadata(archive_path)
        .map_err(|err| format!("failed to stat archive: {err}"))?
        .len();
    if archive_size > MAX_FIXTURE_ARCHIVE_BYTES {
        return Err(format!(
            "archive size {archive_size} bytes exceeds limit ({MAX_FIXTURE_ARCHIVE_BYTES} bytes)"
        ));
    }

    let manifest_text = fs::read_to_string(manifest_path)
        .map_err(|err| format!("failed to read manifest: {err}"))?;
    let manifest: FixtureManifest = serde_json::from_str(&manifest_text)
        .map_err(|err| format!("invalid `.expected.json` manifest: {err}"))?;

    let actual_name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "non-UTF-8 fixture filename".to_owned())?;
    if manifest.fixture != actual_name {
        return Err(format!(
            "manifest `fixture` (`{}`) does not match archive filename (`{actual_name}`)",
            manifest.fixture
        ));
    }
    if manifest.captured_at.trim().is_empty()
        || manifest.host_summary.trim().is_empty()
        || manifest.scenario.trim().is_empty()
    {
        return Err(
            "manifest metadata (`captured_at`/`host_summary`/`scenario`) must not be empty"
                .to_owned(),
        );
    }

    let archive = read_archive_from_path(archive_path)
        .map_err(|err| format!("failed to load/validate archive: {err}"))?;
    validate_archive(&archive).map_err(|err| format!("sanitization check failed: {err}"))?;

    if manifest.expected.requires_qpc_aligned_kernel_etw {
        verify_qpc_aligned_kernel_etw(&archive)?;
    }

    let report =
        analyze_archive_default(&archive).map_err(|err| format!("diagnosis failed: {err}"))?;

    if report.primary.kind != manifest.expected.primary_kind {
        return Err(format!(
            "primary bottleneck mismatch: expected {:?}, got {:?}",
            manifest.expected.primary_kind, report.primary.kind
        ));
    }
    if report.primary.confidence < manifest.expected.primary_min_confidence {
        return Err(format!(
            "primary confidence {:?} is below expected minimum {:?}",
            report.primary.confidence, manifest.expected.primary_min_confidence
        ));
    }

    if let Some(expected_secondary) = manifest.expected.secondary_kind {
        let actual = report.secondary.as_ref().map(|item| item.kind);
        if actual != Some(expected_secondary) {
            return Err(format!(
                "secondary bottleneck mismatch: expected Some({expected_secondary:?}), got {actual:?}"
            ));
        }
    } else if manifest.expected.forbid_secondary && report.secondary.is_some() {
        return Err(format!(
            "expected no secondary bottleneck, got {:?}",
            report.secondary.as_ref().map(|item| item.kind)
        ));
    }

    if let Some(expected_fg) = manifest.expected.frame_gen_detected
        && report.frame_gen_detected != expected_fg
    {
        return Err(format!(
            "`frame_gen_detected` mismatch: expected {expected_fg}, got {}",
            report.frame_gen_detected
        ));
    }

    for expected_cause in &manifest.expected.expected_stutter_causes {
        if !report
            .stutter_breakdown
            .iter()
            .any(|item| item.cause == *expected_cause && item.count > 0)
        {
            return Err(format!(
                "expected stutter cause `{expected_cause:?}` with count > 0, got {:?}",
                report.stutter_breakdown
            ));
        }
    }

    let secondary_desc = report
        .secondary
        .as_ref()
        .map_or_else(|| "none".to_owned(), |s| format!("{:?}", s.kind));
    Ok(format!(
        "{rel_label} -> primary={:?}({:?}), secondary={secondary_desc}, stutters={}, size={} KiB",
        report.primary.kind,
        report.primary.confidence,
        report.metrics.total_stutters,
        archive_size.div_ceil(1024)
    ))
}

fn verify_qpc_aligned_kernel_etw(archive: &TraceArchive) -> Result<(), String> {
    let min_frame_qpc = archive
        .frames
        .iter()
        .map(|frame| frame.qpc_tick.raw())
        .min()
        .ok_or_else(|| "expected non-empty frames for ETW check".to_owned())?;
    let max_frame_qpc = archive
        .frames
        .iter()
        .map(|frame| frame.qpc_tick.raw())
        .max()
        .ok_or_else(|| "expected non-empty frames for ETW check".to_owned())?;
    let margin = archive.header.qpc_frequency_hz.get().saturating_mul(2);

    let mut total_events = 0usize;
    for sample in &archive.telemetry {
        if sample.kernel_events.is_empty() {
            continue;
        }
        let tick = sample.qpc_tick.raw();
        if tick < min_frame_qpc.saturating_sub(margin)
            || tick > max_frame_qpc.saturating_add(margin)
        {
            return Err(format!(
                "kernel ETW qpc_tick {tick} outside frame QPC domain [{min_frame_qpc}, {max_frame_qpc}]"
            ));
        }
        total_events += sample.kernel_events.len();
    }

    if total_events == 0 {
        return Err("expected at least one QPC-aligned kernel ETW event".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_args(raw: &[&str]) -> Vec<String> {
        raw.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_verify_fixtures_args() {
        let default_args = parse_verify_fixtures_args(&[]).expect("default dir");
        assert_eq!(default_args.dir, PathBuf::from("fixtures"));

        let flag_args =
            parse_verify_fixtures_args(&to_args(&["--dir", "custom_fixtures"])).expect("flag dir");
        assert_eq!(flag_args.dir, PathBuf::from("custom_fixtures"));

        let pos_args = parse_verify_fixtures_args(&to_args(&["other_dir"])).expect("pos dir");
        assert_eq!(pos_args.dir, PathBuf::from("other_dir"));

        assert!(parse_verify_fixtures_args(&to_args(&["--dir"])).is_err());
        assert!(parse_verify_fixtures_args(&to_args(&["--unknown"])).is_err());
        assert!(parse_verify_fixtures_args(&to_args(&["a", "b"])).is_err());
    }

    #[test]
    fn verifies_workspace_fixtures_directory() {
        let fixtures_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .join("fixtures");
        let summary = verify_fixtures_dir(&fixtures_dir).expect("workspace fixtures pass");
        assert!(summary.passed >= 2);
        assert_eq!(summary.failed, 0);
    }
}
