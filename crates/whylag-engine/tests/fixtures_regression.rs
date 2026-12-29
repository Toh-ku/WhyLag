//! Data-driven regression test suite that automatically discovers and validates
//! every sanitized real-world capture under `fixtures/`.
//!
//! Any community PR adding a `<name>.whylag.jsonl.zst` + `<name>.expected.json` pair
//! under `fixtures/` is automatically picked up here and enforced in CI without
//! requiring manual Rust test edits.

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

fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|err| {
        panic!(
            "failed to read fixtures directory `{}`: {err}",
            dir.display()
        )
    });

    for entry in entries {
        let entry = entry
            .unwrap_or_else(|err| panic!("failed to inspect entry in `{}`: {err}", dir.display()));
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

fn verify_qpc_aligned_kernel_etw(fixture_label: &str, archive: &TraceArchive) {
    let min_frame_qpc = archive
        .frames
        .iter()
        .map(|frame| frame.qpc_tick.raw())
        .min()
        .unwrap_or_else(|| panic!("{fixture_label}: expected non-empty frames for ETW check"));
    let max_frame_qpc = archive
        .frames
        .iter()
        .map(|frame| frame.qpc_tick.raw())
        .max()
        .unwrap_or_else(|| panic!("{fixture_label}: expected non-empty frames for ETW check"));
    let margin = archive.header.qpc_frequency_hz.get().saturating_mul(2);

    let mut total_kernel_events = 0usize;
    for sample in &archive.telemetry {
        if sample.kernel_events.is_empty() {
            continue;
        }
        let tick = sample.qpc_tick.raw();
        assert!(
            tick >= min_frame_qpc.saturating_sub(margin)
                && tick <= max_frame_qpc.saturating_add(margin),
            "{fixture_label}: kernel ETW qpc_tick {tick} outside frame QPC domain [{min_frame_qpc}, {max_frame_qpc}]"
        );
        total_kernel_events += sample.kernel_events.len();
    }

    assert!(
        total_kernel_events > 0,
        "{fixture_label}: expected at least one QPC-aligned kernel ETW event"
    );
}

fn verify_single_fixture(root: &Path, archive_path: &Path, manifest_path: &Path) {
    let rel_label = archive_path
        .strip_prefix(root)
        .unwrap_or(archive_path)
        .display()
        .to_string();

    let archive_size = fs::metadata(archive_path)
        .unwrap_or_else(|err| panic!("{rel_label}: failed to stat archive: {err}"))
        .len();
    assert!(
        archive_size <= MAX_FIXTURE_ARCHIVE_BYTES,
        "{rel_label}: archive size {archive_size} bytes exceeds limit ({MAX_FIXTURE_ARCHIVE_BYTES} bytes)"
    );

    let manifest_text = fs::read_to_string(manifest_path)
        .unwrap_or_else(|err| panic!("{rel_label}: failed to read manifest: {err}"));
    let manifest: FixtureManifest = serde_json::from_str(&manifest_text)
        .unwrap_or_else(|err| panic!("{rel_label}: invalid `.expected.json` manifest: {err}"));

    let actual_file_name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .expect("UTF-8 fixture file name");
    assert_eq!(
        manifest.fixture, actual_file_name,
        "{rel_label}: `fixture` field in manifest must match archive filename"
    );
    assert!(
        !manifest.captured_at.trim().is_empty(),
        "{rel_label}: `captured_at` must not be empty"
    );
    assert!(
        !manifest.host_summary.trim().is_empty(),
        "{rel_label}: `host_summary` must not be empty"
    );
    assert!(
        !manifest.scenario.trim().is_empty(),
        "{rel_label}: `scenario` must not be empty"
    );

    let archive = read_archive_from_path(archive_path)
        .unwrap_or_else(|err| panic!("{rel_label}: archive failed load/validation: {err}"));
    validate_archive(&archive)
        .unwrap_or_else(|err| panic!("{rel_label}: archive failed sanitization check: {err}"));

    if manifest.expected.requires_qpc_aligned_kernel_etw {
        verify_qpc_aligned_kernel_etw(&rel_label, &archive);
    }

    let report = analyze_archive_default(&archive)
        .unwrap_or_else(|err| panic!("{rel_label}: diagnosis failed: {err}"));

    assert_eq!(
        report.primary.kind, manifest.expected.primary_kind,
        "{rel_label}: primary bottleneck mismatch (summary: {})",
        report.primary.summary
    );
    assert!(
        report.primary.confidence >= manifest.expected.primary_min_confidence,
        "{rel_label}: primary confidence {:?} is below expected minimum {:?}",
        report.primary.confidence,
        manifest.expected.primary_min_confidence
    );

    if let Some(expected_secondary) = manifest.expected.secondary_kind {
        assert_eq!(
            report.secondary.as_ref().map(|item| item.kind),
            Some(expected_secondary),
            "{rel_label}: secondary bottleneck mismatch"
        );
    } else if manifest.expected.forbid_secondary {
        assert!(
            report.secondary.is_none(),
            "{rel_label}: expected no secondary bottleneck, got {:?}",
            report.secondary.as_ref().map(|item| item.kind)
        );
    }

    if let Some(expected_fg) = manifest.expected.frame_gen_detected {
        assert_eq!(
            report.frame_gen_detected, expected_fg,
            "{rel_label}: `frame_gen_detected` mismatch"
        );
    }

    for expected_cause in &manifest.expected.expected_stutter_causes {
        assert!(
            report
                .stutter_breakdown
                .iter()
                .any(|item| item.cause == *expected_cause && item.count > 0),
            "{rel_label}: expected stutter cause `{expected_cause:?}` with count > 0, got {:?}",
            report.stutter_breakdown
        );
    }
}

#[test]
fn all_fixtures_are_paired_sanitized_and_pass_diagnosis_regression() {
    let root = fixtures_root();
    assert!(
        root.is_dir(),
        "fixtures directory not found at `{}`",
        root.display()
    );

    let mut files = Vec::new();
    collect_files_recursive(&root, &mut files);
    files.sort();

    let mut archives: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
    let mut manifests: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();

    for path in files {
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(stem) = file_name.strip_suffix(ARCHIVE_SUFFIX) {
            let key = path.with_file_name(stem);
            archives.insert(key, path);
        } else if let Some(stem) = file_name.strip_suffix(EXPECTED_SUFFIX) {
            let key = path.with_file_name(stem);
            manifests.insert(key, path);
        }
    }

    assert!(
        !archives.is_empty(),
        "expected at least one `{ARCHIVE_SUFFIX}` fixture under `{}`",
        root.display()
    );

    for (key, archive_path) in &archives {
        assert!(
            manifests.contains_key(key),
            "orphan fixture archive without matching `{EXPECTED_SUFFIX}` manifest: {}",
            archive_path.display()
        );
    }
    for (key, manifest_path) in &manifests {
        assert!(
            archives.contains_key(key),
            "orphan fixture manifest without matching `{ARCHIVE_SUFFIX}` archive: {}",
            manifest_path.display()
        );
    }

    for (key, archive_path) in &archives {
        verify_single_fixture(&root, archive_path, &manifests[key]);
    }
}
