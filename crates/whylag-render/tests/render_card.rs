//! End-to-end PNG diagnosis card rasterization tests using real sanitized `fixtures/`.

use std::path::Path;

use whylag_engine::{analyze_archive_default, analyze_archive_with_locale};
use whylag_render::{RenderConfig, RenderError, render_report_to_png, render_report_to_svg};
use whylag_schema::{ReportLocale, read_archive_from_path};

#[test]
fn renders_real_d4_etw_fixture_in_english_into_valid_hidpi_png() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("fixture loads");
    let report =
        analyze_archive_with_locale(&archive, ReportLocale::EnUs).expect("english diagnosis ok");

    let cfg = RenderConfig::default();
    let svg = render_report_to_svg(&report, &cfg).expect("english svg renders");
    assert!(svg.contains("PC Game Stutter &amp; Bottleneck Doctor"));
    assert!(svg.contains("Recommended Actions"));
    assert!(svg.contains("100% Local &amp; Offline"));
    assert!(!svg.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)));

    let rendered = render_report_to_png(&report, &cfg).expect("english png renders");
    assert!(rendered.bytes.len() > 16_000, "PNG unexpectedly small");
    assert_eq!(&rendered.bytes[..8], b"\x89PNG\r\n\x1A\n");
    assert_eq!(rendered.width, 1840);
    assert!(rendered.height >= 1400 && rendered.height <= 3600);
}

#[test]
fn renders_real_d4_etw_fixture_into_valid_hidpi_png() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("fixture loads");
    let report = analyze_archive_default(&archive).expect("diagnosis succeeds");

    let rendered = render_report_to_png(&report, &RenderConfig::default()).expect("png renders");

    // Standard PNG signature (`\x89PNG\r\n\x1A\n`).
    assert!(rendered.bytes.len() > 16_000, "PNG unexpectedly small");
    assert_eq!(
        &rendered.bytes[..8],
        b"\x89PNG\r\n\x1A\n",
        "invalid PNG magic header"
    );
    // Logical 920px * 2.0 scale = 1840px wide HiDPI card.
    assert_eq!(rendered.width, 1840);
    assert!(
        rendered.height >= 1400 && rendered.height <= 3600,
        "unexpected card height: {}",
        rendered.height
    );
}

#[test]
fn rejects_out_of_range_scale_factor() {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("fixture loads");
    let report = analyze_archive_default(&archive).expect("diagnosis succeeds");

    let bad_cfg = RenderConfig {
        scale: 0.0,
        ..RenderConfig::default()
    };
    let err = render_report_to_png(&report, &bad_cfg).unwrap_err();
    assert!(matches!(err, RenderError::InvalidScale { .. }));
}
