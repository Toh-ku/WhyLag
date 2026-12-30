//! DPI-independent SVG diagnosis card generator with CJK-aware text wrapping,
//! minimalist light tonal layering, and shift-left privacy validation.

use std::fmt::Write as _;

use whylag_schema::{
    ActionPriority, Confidence, DiagnosisReport, MetricValue, ReportLocale, SeverityLight,
    StutterCause, contains_personal_path,
};

use crate::error::RenderError;

/// Logical canvas width in SVG user units (`920 px`, producing `1840 px` wide PNG at `2x` scale).
pub const CARD_LOGICAL_WIDTH: f32 = 920.0;

const OUTER_PAD: f32 = 28.0;
const INNER_WIDTH: f32 = CARD_LOGICAL_WIDTH - OUTER_PAD * 2.0; // 864.0
const CARD_PAD_X: f32 = 26.0;
const SECTION_GAP: f32 = 16.0;

fn count_f32(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}

/// Escapes XML special characters so arbitrary sanitized game titles render safely in SVG.
#[must_use]
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// Estimates visual horizontal width in narrow-ASCII units (`1.0` ≈ one Latin lowercase letter,
/// `2.0` ≈ one full-width CJK ideograph).
#[must_use]
pub fn visual_units(text: &str) -> f32 {
    text.chars().map(char_visual_units).sum()
}

fn char_visual_units(ch: char) -> f32 {
    if is_wide_cjk(ch) {
        2.0
    } else if matches!(
        ch,
        ' ' | '.' | ',' | ':' | ';' | '!' | '|' | 'i' | 'l' | '1' | '\'' | '"'
    ) {
        0.65
    } else if ch.is_ascii_uppercase() || matches!(ch, 'W' | 'M' | '%' | '@' | '&') {
        1.2
    } else {
        1.0
    }
}

fn is_wide_cjk(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x2E80..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FA1F
    ) || matches!(
        ch,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '（'
            | '）'
            | '【'
            | '】'
            | '《'
            | '》'
            | '“'
            | '”'
            | '—'
            | '…'
            | '·'
    )
}

fn is_kinsoku_no_line_start(ch: char) -> bool {
    matches!(
        ch,
        '。' | '，'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '）'
            | '】'
            | '》'
            | '”'
            | '’'
            | '.'
            | ','
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
    )
}

/// Wraps mixed Chinese/ASCII text into lines whose visual width does not exceed `max_units`,
/// respecting Chinese Kinsoku (避头点) so closing punctuation never orphans onto a new line.
#[must_use]
pub fn wrap_text(text: &str, max_units: f32) -> Vec<String> {
    let limit = max_units.max(8.0);
    let mut lines = Vec::new();

    for paragraph in text.lines() {
        let trimmed = paragraph.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut current = String::new();
        let mut current_units = 0.0_f32;
        let mut last_break_byte: Option<usize> = None;

        for ch in trimmed.chars() {
            let w = char_visual_units(ch);
            if current_units + w > limit && !current.is_empty() && !is_kinsoku_no_line_start(ch) {
                if let Some(break_idx) =
                    last_break_byte.filter(|&idx| idx > 0 && idx < current.len())
                    && !is_wide_cjk(ch)
                {
                    let head = current[..break_idx].trim_end().to_owned();
                    let tail = current[break_idx..].trim_start().to_owned();
                    if !head.is_empty() {
                        lines.push(head);
                    }
                    current = tail;
                    current_units = visual_units(&current);
                    last_break_byte = None;
                } else {
                    lines.push(current.trim_end().to_owned());
                    current.clear();
                    current_units = 0.0;
                    last_break_byte = None;
                }
            }

            if current.is_empty() && ch == ' ' {
                continue;
            }
            current.push(ch);
            current_units += w;
            if ch == ' ' || is_wide_cjk(ch) {
                last_break_byte = Some(current.len());
            }
        }

        let rem = current.trim();
        if !rem.is_empty() {
            lines.push(rem.to_owned());
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Validates that no user-visible text field in [`DiagnosisReport`] leaks a personal filesystem path.
///
/// # Errors
///
/// Returns [`RenderError::UnsanitizedContent`] if any field matches [`contains_personal_path`].
pub fn validate_report_privacy(report: &DiagnosisReport) -> Result<(), RenderError> {
    let check = |field: &str, val: &str| -> Result<(), RenderError> {
        if contains_personal_path(val) {
            return Err(RenderError::UnsanitizedContent {
                field: field.to_owned(),
            });
        }
        Ok(())
    };

    check("game_name", &report.game_name)?;
    check("hardware_summary", &report.hardware_summary)?;
    check("primary.label", &report.primary.label)?;
    check("primary.summary", &report.primary.summary)?;
    for (idx, ev) in report.primary.evidence.iter().enumerate() {
        check(&format!("primary.evidence[{idx}]"), ev)?;
    }
    if let Some(sec) = &report.secondary {
        check("secondary.label", &sec.label)?;
        check("secondary.summary", &sec.summary)?;
        for (idx, ev) in sec.evidence.iter().enumerate() {
            check(&format!("secondary.evidence[{idx}]"), ev)?;
        }
    }
    for (idx, st) in report.stutter_breakdown.iter().enumerate() {
        check(&format!("stutter_breakdown[{idx}].detail"), &st.detail)?;
    }
    for (idx, act) in report.actions.iter().enumerate() {
        check(&format!("actions[{idx}].badge"), &act.badge)?;
        check(&format!("actions[{idx}].detail"), &act.detail)?;
    }
    Ok(())
}

/// Builds a complete, self-contained SVG document and its logical `(width, height)` for `report`.
///
/// # Errors
///
/// Returns [`RenderError::UnsanitizedContent`] if the report contains an unsanitized local path.
pub fn build_diagnosis_svg(
    report: &DiagnosisReport,
    font_family: &str,
) -> Result<(String, f32, f32), RenderError> {
    validate_report_privacy(report)?;

    let mut body = String::with_capacity(16 * 1024);
    let mut y = OUTER_PAD;

    y = render_header(&mut body, report, y) + SECTION_GAP;
    y = render_verdict_card(&mut body, report, y) + SECTION_GAP;
    y = render_fluency_row(&mut body, report, y) + SECTION_GAP;
    y = render_stutter_card(&mut body, report, y) + SECTION_GAP;
    y = render_actions_card(&mut body, report, y) + SECTION_GAP;
    y = render_pro_metrics_card(&mut body, report, y) + 14.0;

    let footer_y = y + 14.0;
    let x_left = OUTER_PAD + 4.0;
    let x_right = CARD_LOGICAL_WIDTH - OUTER_PAD - 4.0;
    let ver = env!("CARGO_PKG_VERSION");
    let footer_left = if report.locale.is_english() {
        "100% Local &amp; Offline · Privacy Sanitized"
    } else {
        "100% 本地离线诊断 · 已自动脱敏处理"
    };
    let _ = writeln!(
        body,
        r#"  <text x="{x_left:.1}" y="{footer_y:.1}" class="subtle" font-size="12">{footer_left}</text>"#,
    );
    let _ = writeln!(
        body,
        r#"  <text x="{x_right:.1}" y="{footer_y:.1}" class="subtle" font-size="12" text-anchor="end">Diagnosed by WhyLag v{ver}</text>"#,
    );

    let total_height = (footer_y + OUTER_PAD).ceil();
    let escaped_fonts = escape_xml(font_family);
    let w = CARD_LOGICAL_WIDTH;
    let h = total_height;

    let mut svg = String::with_capacity(body.len() + 1024);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.0}" height="{h:.0}" viewBox="0 0 {w:.0} {h:.0}">"#,
    );
    let _ = writeln!(
        svg,
        r##"  <style>
    text {{ font-family: {escaped_fonts}; }}
    .title {{ fill: #111827; font-weight: 700; }}
    .heading {{ fill: #111827; font-weight: 700; }}
    .body {{ fill: #1F2937; font-weight: 400; }}
    .muted {{ fill: #6B7280; font-weight: 400; }}
    .subtle {{ fill: #8B95A5; font-weight: 400; }}
    .kpi-label {{ fill: #6B7280; font-weight: 600; }}
    .kpi-value {{ font-weight: 700; }}
  </style>
  <rect width="{w:.0}" height="{h:.0}" fill="#F4F5F7"/>"##,
    );
    svg.push_str(&body);
    svg.push_str("</svg>\n");

    Ok((svg, CARD_LOGICAL_WIDTH, total_height))
}

fn draw_brand_mark(out: &mut String, x0: f32, mark_y: f32) {
    let _ = writeln!(
        out,
        r##"  <rect x="{x0:.1}" y="{mark_y:.1}" width="20" height="20" rx="6" fill="#111827"/>"##,
    );
    let p1x = x0 + 3.0;
    let p2x = x0 + 6.5;
    let p3x = x0 + 8.8;
    let p4x = x0 + 11.4;
    let p5x = x0 + 13.6;
    let p6x = x0 + 17.0;
    let py_mid = mark_y + 10.5;
    let py_hi = mark_y + 5.0;
    let py_lo = mark_y + 15.2;
    let py_end = mark_y + 9.5;
    let _ = writeln!(
        out,
        r##"  <polyline points="{p1x:.1},{py_mid:.1} {p2x:.1},{py_mid:.1} {p3x:.1},{py_hi:.1} {p4x:.1},{py_lo:.1} {p5x:.1},{py_end:.1} {p6x:.1},{py_end:.1}" fill="none" stroke="#FFFFFF" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"##,
    );
}

fn render_header(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let hw_lines = wrap_text(&report.hardware_summary, 104.0);
    let hw_line_h = 20.0_f32;
    let card_h = 98.0 + count_f32(hw_lines.len()) * hw_line_h;

    let _ = writeln!(
        out,
        r##"  <rect x="{OUTER_PAD:.1}" y="{y:.1}" width="{INNER_WIDTH:.1}" height="{card_h:.1}" rx="16" fill="#FFFFFF"/>"##,
    );

    let en = report.locale.is_english();
    let x0 = OUTER_PAD + CARD_PAD_X;
    draw_brand_mark(out, x0, y + 18.0);

    let brand_y = y + 32.5;
    let brand_x = x0 + 27.0;
    let (brand_title, brand_sub, x_sub) = if en {
        (
            "WhyLag",
            "PC Game Stutter &amp; Bottleneck Doctor",
            brand_x + 58.0,
        )
    } else {
        (
            "WhyLag · 为啥卡",
            "PC 游戏卡顿与硬件瓶颈诊断卡",
            brand_x + 122.0,
        )
    };
    let _ = writeln!(
        out,
        r##"  <text x="{brand_x:.1}" y="{brand_y:.1}" fill="#111827" font-size="13.5" font-weight="700">{brand_title}</text>"##,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{x_sub:.1}" y="{brand_y:.1}" class="subtle" font-size="12">{brand_sub}</text>"#,
    );

    let mut pill_x_right = OUTER_PAD + INNER_WIDTH - CARD_PAD_X;
    let (fg_text, fg_pill_bg, fg_text_color) = match (en, report.frame_gen_detected) {
        (true, true) => ("Frame Gen: ON", "#EEF2FF", "#4338CA"),
        (true, false) => ("Frame Gen: OFF", "#F3F4F6", "#6B7280"),
        (false, true) => ("帧生成: 已开启", "#EEF2FF", "#4338CA"),
        (false, false) => ("帧生成: 未开启", "#F3F4F6", "#6B7280"),
    };
    pill_x_right = draw_right_pill(
        out,
        pill_x_right,
        y + 16.0,
        fg_text,
        fg_pill_bg,
        fg_text_color,
        11.5,
    );

    let dur_text = if en {
        format!("Valid {}", format_duration(report.effective_duration_secs))
    } else {
        format!(
            "有效时长 {}",
            format_duration(report.effective_duration_secs)
        )
    };
    pill_x_right = draw_right_pill(
        out,
        pill_x_right - 8.0,
        y + 16.0,
        &dur_text,
        "#F3F4F6",
        "#4B5563",
        11.5,
    );

    if let Some(res) = report.resolution {
        let res_text = format!("{}×{}", res.width, res.height);
        let _ = draw_right_pill(
            out,
            pill_x_right - 8.0,
            y + 16.0,
            &res_text,
            "#F3F4F6",
            "#4B5563",
            11.5,
        );
    }

    let game_y = y + 68.0;
    let game_title = escape_xml(&truncate_visual(&report.game_name, 52.0));
    let _ = writeln!(
        out,
        r#"  <text x="{x0:.1}" y="{game_y:.1}" class="title" font-size="24">{game_title}</text>"#,
    );

    let mut line_y = y + 95.0;
    for line in &hw_lines {
        let escaped = escape_xml(line);
        let _ = writeln!(
            out,
            r##"  <text x="{x0:.1}" y="{line_y:.1}" fill="#6B7280" font-size="13">{escaped}</text>"##,
        );
        line_y += hw_line_h;
    }

    y + card_h
}

fn wrap_evidence_lines(evidence: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    for ev in evidence {
        for (idx, wrapped) in wrap_text(ev, 106.0).into_iter().enumerate() {
            if idx == 0 {
                lines.push(format!("· {wrapped}"));
            } else {
                lines.push(format!("  {wrapped}"));
            }
        }
    }
    lines
}

fn render_verdict_card(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let en = report.locale.is_english();
    let (accent, tint_bg, accent_text, light_label) =
        severity_palette(report.severity, report.locale);
    let summary_lines = wrap_text(&report.primary.summary, 100.0);
    let evidence_lines = wrap_evidence_lines(&report.primary.evidence);

    let sec_h = if report.secondary.is_some() {
        26.0
    } else {
        0.0
    };
    let summary_h = count_f32(summary_lines.len()) * 23.0;
    let evidence_h = if evidence_lines.is_empty() {
        0.0
    } else {
        10.0 + count_f32(evidence_lines.len()) * 20.0
    };
    let card_h = 56.0 + sec_h + summary_h + evidence_h + 14.0;

    let _ = writeln!(
        out,
        r#"  <rect x="{OUTER_PAD:.1}" y="{y:.1}" width="{INNER_WIDTH:.1}" height="{card_h:.1}" rx="16" fill="{tint_bg}"/>"#,
    );
    let bar_x = OUTER_PAD + 12.0;
    let bar_y = y + 18.0;
    let bar_h = (card_h - 36.0).max(20.0);
    let _ = writeln!(
        out,
        r#"  <rect x="{bar_x:.1}" y="{bar_y:.1}" width="4" height="{bar_h:.1}" rx="2" fill="{accent}"/>"#,
    );

    let x0 = OUTER_PAD + CARD_PAD_X + 6.0;
    let mut cur_y = y + 36.0;

    let primary_title = if en {
        escape_xml(&truncate_visual(
            &format!("Primary: {}", report.primary.label),
            48.0,
        ))
    } else {
        escape_xml(&truncate_visual(
            &format!("主因：{}", report.primary.label),
            46.0,
        ))
    };
    let _ = writeln!(
        out,
        r#"  <text x="{x0:.1}" y="{cur_y:.1}" class="title" font-size="19.5">{primary_title}</text>"#,
    );

    let mut right_x = OUTER_PAD + INNER_WIDTH - CARD_PAD_X;
    let (conf_text, conf_bg, conf_color) =
        confidence_badge(report.primary.confidence, report.locale);
    right_x = draw_right_pill(out, right_x, y + 18.0, conf_text, conf_bg, conf_color, 11.5);
    let _ = draw_right_pill(
        out,
        right_x - 8.0,
        y + 18.0,
        light_label,
        "#FFFFFF",
        accent_text,
        11.5,
    );

    if let Some(sec) = &report.secondary {
        cur_y += 26.0;
        let (sec_conf_text, _, _) = confidence_badge(sec.confidence, report.locale);
        let sec_line = if en {
            escape_xml(&format!("Secondary: {} ({sec_conf_text})", sec.label))
        } else {
            escape_xml(&format!("次因：{}（{sec_conf_text}）", sec.label))
        };
        let _ = writeln!(
            out,
            r##"  <text x="{x0:.1}" y="{cur_y:.1}" fill="#4B5563" font-size="13.5" font-weight="600">{sec_line}</text>"##,
        );
    }

    cur_y += 28.0;
    for line in &summary_lines {
        let escaped = escape_xml(line);
        let _ = writeln!(
            out,
            r##"  <text x="{x0:.1}" y="{cur_y:.1}" fill="#1F2937" font-size="14.5">{escaped}</text>"##,
        );
        cur_y += 23.0;
    }

    if !evidence_lines.is_empty() {
        cur_y += 8.0;
        for line in &evidence_lines {
            let escaped = escape_xml(line);
            let _ = writeln!(
                out,
                r##"  <text x="{x0:.1}" y="{cur_y:.1}" fill="#4B5563" font-size="12.5">{escaped}</text>"##,
            );
            cur_y += 20.0;
        }
    }

    y + card_h
}

fn build_fluency_kpis(
    report: &DiagnosisReport,
    avg_color: &'static str,
    low_color: &'static str,
    stutter_color: &'static str,
    stutter_tag: &'static str,
) -> [(&'static str, String, &'static str, String); 3] {
    if report.locale.is_english() {
        [
            (
                "Effective Avg FPS",
                format!("{:.1} FPS", report.metrics.avg_fps),
                avg_color,
                format!("Filtered {:.1}s menus", report.filtered_dirty_secs),
            ),
            (
                "1% Low FPS",
                format!("{:.1} FPS", report.metrics.one_percent_low_fps),
                low_color,
                "Slowest 1% pacing floor".to_owned(),
            ),
            (
                "Noticeable Stutters",
                format!("{}", report.metrics.total_stutters),
                stutter_color,
                format!("{:.1}/min · {stutter_tag}", report.metrics.stutters_per_min),
            ),
        ]
    } else {
        [
            (
                "有效平均帧",
                format!("{:.1} FPS", report.metrics.avg_fps),
                avg_color,
                format!("已过滤 {:.1}s 菜单/切屏", report.filtered_dirty_secs),
            ),
            (
                "流畅底线 (1% Low)",
                format!("{:.1} FPS", report.metrics.one_percent_low_fps),
                low_color,
                "最慢 1% 帧节奏下限".to_owned(),
            ),
            (
                "明显卡顿",
                format!("{} 次", report.metrics.total_stutters),
                stutter_color,
                format!(
                    "{:.1} 次/分钟 · {stutter_tag}",
                    report.metrics.stutters_per_min
                ),
            ),
        ]
    }
}

fn render_fluency_row(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let gap = 14.0_f32;
    let col_w = (INNER_WIDTH - gap * 2.0) / 3.0;
    let card_h = 108.0_f32;

    let avg_color = if report.metrics.avg_fps >= 60.0 {
        "#059669"
    } else if report.metrics.avg_fps >= 40.0 {
        "#D97706"
    } else {
        "#E11D48"
    };

    let low_color = if report.metrics.one_percent_low_fps >= 50.0 {
        "#059669"
    } else if report.metrics.one_percent_low_fps >= 30.0 {
        "#D97706"
    } else {
        "#E11D48"
    };

    let en = report.locale.is_english();
    let (stutter_tag, stutter_color) = if report.metrics.total_stutters == 0 {
        (if en { "None" } else { "极佳" }, "#059669")
    } else if report.metrics.stutters_per_min < 2.0 {
        (if en { "Mild" } else { "轻微" }, "#059669")
    } else if report.metrics.stutters_per_min < 6.0 {
        (if en { "Frequent" } else { "偏多" }, "#D97706")
    } else {
        (if en { "Severe" } else { "严重" }, "#E11D48")
    };

    let kpis = build_fluency_kpis(report, avg_color, low_color, stutter_color, stutter_tag);

    for (idx, (label, value, color, sub)) in kpis.iter().enumerate() {
        let x = OUTER_PAD + count_f32(idx) * (col_w + gap);
        let tx = x + 22.0;
        let label_y = y + 29.0;
        let val_y = y + 68.0;
        let sub_y = y + 92.0;
        let escaped_label = escape_xml(label);
        let escaped_value = escape_xml(value);
        let escaped_sub = escape_xml(sub);
        let _ = writeln!(
            out,
            r##"  <rect x="{x:.1}" y="{y:.1}" width="{col_w:.1}" height="{card_h:.1}" rx="14" fill="#FFFFFF"/>"##,
        );
        let _ = writeln!(
            out,
            r#"  <text x="{tx:.1}" y="{label_y:.1}" class="kpi-label" font-size="12.5">{escaped_label}</text>"#,
        );
        let _ = writeln!(
            out,
            r#"  <text x="{tx:.1}" y="{val_y:.1}" class="kpi-value" fill="{color}" font-size="30">{escaped_value}</text>"#,
        );
        let _ = writeln!(
            out,
            r#"  <text x="{tx:.1}" y="{sub_y:.1}" class="subtle" font-size="12">{escaped_sub}</text>"#,
        );
    }

    y + card_h
}

struct StutterRow {
    badge: String,
    cause_name: &'static str,
    bar_color: &'static str,
    ratio: f32,
    detail_lines: Vec<String>,
    row_h: f32,
}

fn render_stutter_card(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let en = report.locale.is_english();
    let max_count = report
        .stutter_breakdown
        .iter()
        .map(|s| s.count)
        .max()
        .unwrap_or(1)
        .max(1);

    let rows: Vec<StutterRow> = report
        .stutter_breakdown
        .iter()
        .map(|item| {
            let (cause_name, bar_color) = stutter_cause_style(item.cause, report.locale);
            let detail_lines = wrap_text(&item.detail, 94.0);
            let row_h = 28.0 + count_f32(detail_lines.len()) * 19.0 + 12.0;
            #[allow(clippy::cast_precision_loss)]
            let ratio = (item.count as f32 / max_count as f32).clamp(0.08, 1.0);
            StutterRow {
                badge: format!("{}×", item.count),
                cause_name,
                bar_color,
                ratio,
                detail_lines,
                row_h,
            }
        })
        .collect();

    let content_h: f32 = if rows.is_empty() {
        40.0
    } else {
        rows.iter().map(|r| r.row_h).sum()
    };
    let card_h = 56.0 + content_h + 10.0;
    let x0 = OUTER_PAD + CARD_PAD_X;
    let xr = OUTER_PAD + INNER_WIDTH - CARD_PAD_X;
    let title_y = y + 32.0;

    let _ = writeln!(
        out,
        r##"  <rect x="{OUTER_PAD:.1}" y="{y:.1}" width="{INNER_WIDTH:.1}" height="{card_h:.1}" rx="16" fill="#FFFFFF"/>"##,
    );
    let heading = if en {
        "Stutter Breakdown"
    } else {
        "卡顿元凶拆解"
    };
    let _ = writeln!(
        out,
        r#"  <text x="{x0:.1}" y="{title_y:.1}" class="heading" font-size="15.5">{heading}</text>"#,
    );
    let sub = escape_xml(&if en {
        format!("{} noticeable spikes", report.metrics.total_stutters)
    } else {
        format!("共 {} 次明显卡顿", report.metrics.total_stutters)
    });
    let _ = writeln!(
        out,
        r#"  <text x="{xr:.1}" y="{title_y:.1}" class="subtle" font-size="12" text-anchor="end">{sub}</text>"#,
    );

    let mut cur_y = y + 54.0;
    if rows.is_empty() {
        let empty_y = cur_y + 18.0;
        let empty_msg = if en {
            "Smooth effective gameplay — no noticeable stutters observed."
        } else {
            "有效游玩段流畅平稳，未观测到明显卡顿。"
        };
        let _ = writeln!(
            out,
            r##"  <text x="{x0:.1}" y="{empty_y:.1}" fill="#059669" font-size="14" font-weight="500">{empty_msg}</text>"##,
        );
    } else {
        for row in &rows {
            draw_stutter_row(out, x0, cur_y, row);
            cur_y += row.row_h;
        }
    }

    y + card_h
}

fn draw_stutter_row(out: &mut String, x0: f32, cur_y: f32, row: &StutterRow) {
    let bar_track_w = 220.0_f32;
    let bar_x = OUTER_PAD + INNER_WIDTH - CARD_PAD_X - bar_track_w;
    let bx = x0 + 25.0;
    let tx = x0 + 62.0;
    let badge_ty = cur_y + 15.5;
    let cause_ty = cur_y + 16.0;
    let bar_y = cur_y + 8.0;
    let fill_w = (bar_track_w * row.ratio).max(8.0);
    let color = row.bar_color;
    let badge = escape_xml(&row.badge);
    let cause_name = escape_xml(row.cause_name);

    let _ = writeln!(
        out,
        r##"  <rect x="{x0:.1}" y="{cur_y:.1}" width="50" height="22" rx="6" fill="#F3F4F6"/>"##,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{bx:.1}" y="{badge_ty:.1}" fill="{color}" font-size="12.5" font-weight="700" text-anchor="middle">{badge}</text>"#,
    );
    let _ = writeln!(
        out,
        r##"  <text x="{tx:.1}" y="{cause_ty:.1}" fill="#111827" font-size="14" font-weight="600">{cause_name}</text>"##,
    );
    let _ = writeln!(
        out,
        r##"  <rect x="{bar_x:.1}" y="{bar_y:.1}" width="{bar_track_w:.1}" height="6" rx="3" fill="#EAECEF"/>"##,
    );
    let _ = writeln!(
        out,
        r#"  <rect x="{bar_x:.1}" y="{bar_y:.1}" width="{fill_w:.1}" height="6" rx="3" fill="{color}"/>"#,
    );

    let mut detail_y = cur_y + 38.0;
    for line in &row.detail_lines {
        let escaped = escape_xml(line);
        let _ = writeln!(
            out,
            r##"  <text x="{tx:.1}" y="{detail_y:.1}" fill="#4B5563" font-size="13">{escaped}</text>"##,
        );
        detail_y += 19.0;
    }
}

struct ActionRow {
    index: usize,
    badge: String,
    badge_bg: &'static str,
    badge_color: &'static str,
    badge_w: f32,
    lines: Vec<String>,
    box_h: f32,
}

fn render_actions_card(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let rows: Vec<ActionRow> = report
        .actions
        .iter()
        .enumerate()
        .map(|(idx, act)| {
            let (badge_bg, badge_color) = action_priority_colors(act.priority);
            let badge_w = pill_width(&act.badge, 11.0, 9.0);
            let lines = wrap_text(&act.detail, 94.0);
            let box_h = 34.0 + count_f32(lines.len()) * 20.0 + 12.0;
            ActionRow {
                index: idx + 1,
                badge: act.badge.clone(),
                badge_bg,
                badge_color,
                badge_w,
                lines,
                box_h,
            }
        })
        .collect();

    let row_gap = 8.0_f32;
    let content_h: f32 = if rows.is_empty() {
        36.0
    } else {
        rows.iter().map(|r| r.box_h).sum::<f32>()
            + count_f32(rows.len().saturating_sub(1)) * row_gap
    };
    let card_h = 54.0 + content_h + 20.0;
    let x0 = OUTER_PAD + CARD_PAD_X;
    let xr = OUTER_PAD + INNER_WIDTH - CARD_PAD_X;
    let title_y = y + 32.0;

    let _ = writeln!(
        out,
        r##"  <rect x="{OUTER_PAD:.1}" y="{y:.1}" width="{INNER_WIDTH:.1}" height="{card_h:.1}" rx="16" fill="#FFFFFF"/>"##,
    );
    let en = report.locale.is_english();
    let heading = if en {
        "Recommended Actions"
    } else {
        "优先行动清单"
    };
    let sub = if en {
        "Free quick wins first"
    } else {
        "先免费调优，最后考虑升级"
    };
    let _ = writeln!(
        out,
        r#"  <text x="{x0:.1}" y="{title_y:.1}" class="heading" font-size="15.5">{heading}</text>"#,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{xr:.1}" y="{title_y:.1}" class="subtle" font-size="12" text-anchor="end">{sub}</text>"#,
    );

    let mut cur_y = y + 50.0;
    if rows.is_empty() {
        let empty_y = cur_y + 18.0;
        let empty_msg = if en {
            "No extra action required — your current setup is running smoothly."
        } else {
            "当前无需额外操作，保持现有配置即可。"
        };
        let _ = writeln!(
            out,
            r#"  <text x="{x0:.1}" y="{empty_y:.1}" class="muted" font-size="13.5">{empty_msg}</text>"#,
        );
    } else {
        let box_w = INNER_WIDTH - CARD_PAD_X * 2.0;
        for row in &rows {
            draw_action_row(out, x0, cur_y, box_w, row);
            cur_y += row.box_h + row_gap;
        }
    }

    y + card_h
}

fn draw_action_row(out: &mut String, x0: f32, cur_y: f32, box_w: f32, row: &ActionRow) {
    let box_h = row.box_h;
    let cx = x0 + 24.0;
    let cy = cur_y + 22.0;
    let num_y = cur_y + 26.0;
    let px = x0 + 46.0;
    let badge_top_y = cur_y + 11.0;
    let badge_text_y = cur_y + 25.5;
    let bw = row.badge_w;
    let bg = row.badge_bg;
    let fg = row.badge_color;
    let badge_center_x = px + bw / 2.0;
    let badge = escape_xml(&row.badge);
    let idx = row.index;

    let _ = writeln!(
        out,
        r##"  <rect x="{x0:.1}" y="{cur_y:.1}" width="{box_w:.1}" height="{box_h:.1}" rx="11" fill="#F7F8FA"/>"##,
    );
    let _ = writeln!(
        out,
        r##"  <circle cx="{cx:.1}" cy="{cy:.1}" r="11" fill="#EAECEF"/>"##,
    );
    let _ = writeln!(
        out,
        r##"  <text x="{cx:.1}" y="{num_y:.1}" fill="#374151" font-size="12" font-weight="700" text-anchor="middle">{idx}</text>"##,
    );
    let _ = writeln!(
        out,
        r#"  <rect x="{px:.1}" y="{badge_top_y:.1}" width="{bw:.1}" height="21" rx="6" fill="{bg}"/>"#,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{badge_center_x:.1}" y="{badge_text_y:.1}" fill="{fg}" font-size="11" font-weight="600" text-anchor="middle">{badge}</text>"#,
    );

    let mut line_y = cur_y + 50.0;
    for line in &row.lines {
        let escaped = escape_xml(line);
        let _ = writeln!(
            out,
            r##"  <text x="{px:.1}" y="{line_y:.1}" fill="#1F2937" font-size="13.5">{escaped}</text>"##,
        );
        line_y += 20.0;
    }
}

fn build_pro_metric_tiles(report: &DiagnosisReport, na: &str) -> [(&'static str, String); 6] {
    let en = report.locale.is_english();
    let pro = &report.pro_metrics;

    let gpu_busy = fmt_metric(pro.gpu_bound_ratio_pct, na, |v| format!("{v:.0}%"));
    let gpu_freq = match (
        pro.gpu_effective_freq_mhz,
        pro.gpu_freq_ratio_to_nominal_pct,
    ) {
        (MetricValue::Available(mhz), MetricValue::Available(pct)) => {
            if en {
                format!("{mhz:.0} MHz ({pct:.0}% nom.)")
            } else {
                format!("{mhz:.0} MHz ({pct:.0}% 标称)")
            }
        }
        (MetricValue::Available(mhz), MetricValue::Unavailable) => format!("{mhz:.0} MHz"),
        _ => na.to_owned(),
    };
    let gpu_temp = match (pro.gpu_temp_c, pro.gpu_temp_limited_pct) {
        (MetricValue::Available(c), MetricValue::Available(lim)) => {
            if en {
                format!("{c:.0}°C ({lim:.0}% throttled)")
            } else {
                format!("{c:.0}°C（温限 {lim:.0}%）")
            }
        }
        (MetricValue::Available(c), MetricValue::Unavailable) => format!("{c:.0}°C"),
        _ => na.to_owned(),
    };
    let vram_ded = match (pro.vram_dedicated_gb, pro.vram_total_gb) {
        (MetricValue::Available(used), MetricValue::Available(tot)) => {
            format!("{:.0} / {:.0} MiB", used * 1024.0, tot * 1024.0)
        }
        (MetricValue::Available(used), MetricValue::Unavailable) => {
            format!("{:.0} MiB", used * 1024.0)
        }
        _ => na.to_owned(),
    };
    let vram_shared = fmt_metric(pro.vram_shared_peak_delta_gb, na, |gb| {
        format!("+{:.0} MiB", gb * 1024.0)
    });
    let session_span = if en {
        format!(
            "{} valid / {:.1}s filtered",
            format_duration(report.effective_duration_secs),
            report.filtered_dirty_secs
        )
    } else {
        format!(
            "{} 有效 / 过滤 {:.1}s",
            format_duration(report.effective_duration_secs),
            report.filtered_dirty_secs
        )
    };

    if en {
        [
            ("GPU Busy Ratio", gpu_busy),
            ("Effective GPU Clock", gpu_freq),
            ("GPU Core Temperature", gpu_temp),
            ("Peak / Total Dedicated VRAM", vram_ded),
            ("Shared VRAM Surge (WDDM)", vram_shared),
            ("Effective Sample Window", session_span),
        ]
    } else {
        [
            ("GPU Busy 占比", gpu_busy),
            ("GPU 有效频率", gpu_freq),
            ("GPU 核心温度", gpu_temp),
            ("专用显存峰值 / 总量", vram_ded),
            ("共享显存跃升 (WDDM)", vram_shared),
            ("有效采样窗口", session_span),
        ]
    }
}

fn render_pro_metrics_card(out: &mut String, report: &DiagnosisReport, y: f32) -> f32 {
    let en = report.locale.is_english();
    let na = if en { "N/A" } else { "未提供" };
    let tiles = build_pro_metric_tiles(report, na);

    let card_h = 192.0_f32;
    let x0 = OUTER_PAD + CARD_PAD_X;
    let title_y = y + 32.0;
    let heading = if en {
        "Hardware Telemetry Summary"
    } else {
        "专业硬件指标摘要"
    };
    let _ = writeln!(
        out,
        r##"  <rect x="{OUTER_PAD:.1}" y="{y:.1}" width="{INNER_WIDTH:.1}" height="{card_h:.1}" rx="16" fill="#FFFFFF"/>"##,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{x0:.1}" y="{title_y:.1}" class="heading" font-size="15">{heading}</text>"#,
    );

    let grid_w = INNER_WIDTH - CARD_PAD_X * 2.0;
    let gap = 10.0_f32;
    let tile_w = (grid_w - gap * 2.0) / 3.0;
    let tile_h = 58.0_f32;

    for (idx, (label, val)) in tiles.iter().enumerate() {
        let col = count_f32(idx % 3);
        let row = count_f32(idx / 3);
        let tx = x0 + col * (tile_w + gap);
        let ty = y + 48.0 + row * (tile_h + gap);
        let lx = tx + 14.0;
        let ly = ty + 21.0;
        let vy = ty + 44.0;
        let escaped_label = escape_xml(label);
        let escaped_val = escape_xml(val);
        let val_fill = if val == na { "#9CA3AF" } else { "#111827" };

        let _ = writeln!(
            out,
            r##"  <rect x="{tx:.1}" y="{ty:.1}" width="{tile_w:.1}" height="{tile_h:.1}" rx="10" fill="#F6F7F9"/>"##,
        );
        let _ = writeln!(
            out,
            r#"  <text x="{lx:.1}" y="{ly:.1}" class="subtle" font-size="11.5">{escaped_label}</text>"#,
        );
        let _ = writeln!(
            out,
            r#"  <text x="{lx:.1}" y="{vy:.1}" fill="{val_fill}" font-size="14" font-weight="600">{escaped_val}</text>"#,
        );
    }

    y + card_h
}

fn draw_right_pill(
    out: &mut String,
    right_edge_x: f32,
    y: f32,
    text: &str,
    bg: &str,
    fg: &str,
    font_size: f32,
) -> f32 {
    let w = pill_width(text, font_size, 10.0);
    let x = right_edge_x - w;
    let cx = x + w / 2.0;
    let ty = y + 16.0;
    let escaped = escape_xml(text);
    let _ = writeln!(
        out,
        r#"  <rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="24" rx="12" fill="{bg}"/>"#,
    );
    let _ = writeln!(
        out,
        r#"  <text x="{cx:.1}" y="{ty:.1}" fill="{fg}" font-size="{font_size:.1}" font-weight="600" text-anchor="middle">{escaped}</text>"#,
    );
    x
}

fn pill_width(text: &str, font_size: f32, pad_x: f32) -> f32 {
    (visual_units(text) * (font_size * 0.57) + pad_x * 2.0).ceil()
}

fn truncate_visual(text: &str, max_units: f32) -> String {
    if visual_units(text) <= max_units {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut units = 0.0_f32;
    for ch in text.chars() {
        let w = char_visual_units(ch);
        if units + w + 2.0 > max_units {
            out.push('…');
            break;
        }
        out.push(ch);
        units += w;
    }
    out
}

fn fmt_metric<F: FnOnce(f64) -> String>(metric: MetricValue<f64>, na_label: &str, f: F) -> String {
    match metric {
        MetricValue::Available(v) if v.is_finite() => f(v),
        _ => na_label.to_owned(),
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn format_duration(secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.round() as u64
    } else {
        0
    };
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins:02}:{rem:02}")
}

const fn severity_palette(
    severity: SeverityLight,
    locale: ReportLocale,
) -> (&'static str, &'static str, &'static str, &'static str) {
    let en = locale.is_english();
    match severity {
        SeverityLight::Red => (
            "#E11D48",
            "#FFF1F2",
            "#BE123C",
            if en { "Bottleneck" } else { "明显瓶颈" },
        ),
        SeverityLight::Yellow => (
            "#D97706",
            "#FFFBEB",
            "#B45309",
            if en { "Moderate" } else { "中度瓶颈" },
        ),
        SeverityLight::Green => (
            "#059669",
            "#ECFDF5",
            "#047857",
            if en { "Smooth" } else { "运行平稳" },
        ),
        SeverityLight::GrayUncertain => (
            "#64748B",
            "#EDF0F4",
            "#475569",
            if en { "Uncertain" } else { "证据不足" },
        ),
    }
}

const fn confidence_badge(
    confidence: Confidence,
    locale: ReportLocale,
) -> (&'static str, &'static str, &'static str) {
    let en = locale.is_english();
    match confidence {
        Confidence::High => (
            if en {
                "High Confidence"
            } else {
                "高置信度"
            },
            "#FFFFFF",
            "#047857",
        ),
        Confidence::Medium => (
            if en {
                "Medium Confidence"
            } else {
                "中置信度"
            },
            "#FFFFFF",
            "#B45309",
        ),
        Confidence::Low => (
            if en { "Low Confidence" } else { "低置信度" },
            "#FFFFFF",
            "#475569",
        ),
    }
}

const fn stutter_cause_style(
    cause: StutterCause,
    locale: ReportLocale,
) -> (&'static str, &'static str) {
    let en = locale.is_english();
    match cause {
        StutterCause::VramSpill => (
            if en {
                "VRAM Spill Paging"
            } else {
                "显存溢出换页"
            },
            "#E11D48",
        ),
        StutterCause::RamPaging => (
            if en {
                "System RAM Paging"
            } else {
                "系统内存换页"
            },
            "#EA580C",
        ),
        StutterCause::DiskReadLatency => (
            if en {
                "Disk Read Latency"
            } else {
                "硬盘读取延迟"
            },
            "#D97706",
        ),
        StutterCause::BackgroundProcess => (
            if en {
                "Background Contention"
            } else {
                "后台进程抢占"
            },
            "#7C3AED",
        ),
        StutterCause::CpuSpikeOrShaderCompile => (
            if en {
                "CPU Spike / Shader Compile"
            } else {
                "CPU 尖峰 / 着色器编译"
            },
            "#2563EB",
        ),
        StutterCause::NoHardwareAnomaly => (
            if en {
                "No Hardware Anomaly"
            } else {
                "未见硬件异常"
            },
            "#64748B",
        ),
    }
}

const fn action_priority_colors(priority: ActionPriority) -> (&'static str, &'static str) {
    match priority {
        ActionPriority::FreeImmediate => ("#ECFDF5", "#047857"),
        ActionPriority::MaintenanceOrBackground => ("#FFFBEB", "#B45309"),
        ActionPriority::HardwareUpgrade => ("#EFF6FF", "#1D4ED8"),
    }
}

#[cfg(test)]
mod tests {
    use whylag_schema::{
        ActionRecommendation, BottleneckFinding, BottleneckKind, FluencyMetrics, ProMetricsSummary,
        Resolution, SCHEMA_VERSION, StutterCategorySummary,
    };

    use super::*;

    fn sample_report(severity: SeverityLight) -> DiagnosisReport {
        DiagnosisReport {
            schema_version: SCHEMA_VERSION,
            locale: whylag_schema::ReportLocale::ZhCn,
            game_name: "Test <Game> & Demo".to_owned(),
            resolution: Some(Resolution {
                width: 2560,
                height: 1600,
            }),
            effective_duration_secs: 26.8,
            filtered_dirty_secs: 3.0,
            frame_gen_detected: true,
            hardware_summary:
                "AMD Ryzen 9 7940HX | NVIDIA GeForce RTX 4060 Laptop GPU (7956 MiB) | 15583 MiB RAM | NVMe SSD"
                    .to_owned(),
            severity,
            metrics: FluencyMetrics {
                avg_fps: 80.7,
                one_percent_low_fps: 18.9,
                stutters_per_min: 48.2,
                total_stutters: 21,
            },
            primary: BottleneckFinding {
                kind: BottleneckKind::RamPaging,
                confidence: Confidence::High,
                label: "系统内存不足（触发虚拟内存换页）".to_owned(),
                summary:
                    "物理内存占用持续超载并引发频繁硬分页读盘，建议关闭后台浏览器与常驻软件。"
                        .to_owned(),
                evidence: vec![
                    "物理内存占用中位数 95%".to_owned(),
                    "硬分页读盘中位数 7378 次/秒".to_owned(),
                ],
            },
            secondary: Some(BottleneckFinding {
                kind: BottleneckKind::GpuBound,
                confidence: Confidence::Medium,
                label: "显卡算力瓶颈".to_owned(),
                summary: "显卡持续满载工作。".to_owned(),
                evidence: Vec::new(),
            }),
            stutter_breakdown: vec![StutterCategorySummary {
                cause: StutterCause::RamPaging,
                count: 21,
                detail: "内存吃紧并触发虚拟内存硬分页读盘".to_owned(),
            }],
            actions: vec![
                ActionRecommendation {
                    priority: ActionPriority::FreeImmediate,
                    badge: "免费立即可做".to_owned(),
                    detail: "游玩前关闭高内存占用后台软件。".to_owned(),
                },
                ActionRecommendation {
                    priority: ActionPriority::HardwareUpgrade,
                    badge: "升级参考方向".to_owned(),
                    detail: "建议扩充至双通道 32GB 内存。".to_owned(),
                },
            ],
            pro_metrics: ProMetricsSummary {
                gpu_bound_ratio_pct: MetricValue::Available(93.0),
                gpu_effective_freq_mhz: MetricValue::Available(2595.0),
                gpu_freq_ratio_to_nominal_pct: MetricValue::Unavailable,
                gpu_temp_c: MetricValue::Available(80.0),
                gpu_temp_limited_pct: MetricValue::Unavailable,
                vram_dedicated_gb: MetricValue::Available(3.7),
                vram_total_gb: MetricValue::Available(7.8),
                vram_shared_peak_delta_gb: MetricValue::Unavailable,
            },
            timeline: None,
        }
    }

    #[test]
    fn wraps_mixed_cjk_and_ascii_text_within_visual_limit() {
        let text = "当前显卡显存不足导致频繁借用慢速系统内存（WDDM Shared VRAM Spill），请优先降低贴图质量并开启 DLSS / FSR 质量档。";
        let lines = wrap_text(text, 36.0);
        assert!(lines.len() >= 3);
        for line in &lines {
            assert!(
                visual_units(line) <= 40.0,
                "line exceeded limit: `{line}` ({})",
                visual_units(line)
            );
            assert!(
                !line.starts_with(['。', '，', '、', '）']),
                "line started with orphan punctuation: `{line}`"
            );
        }
    }

    #[test]
    fn builds_valid_escaped_svg_for_all_severity_lights_and_unavailable_metrics() {
        for light in [
            SeverityLight::Red,
            SeverityLight::Yellow,
            SeverityLight::Green,
            SeverityLight::GrayUncertain,
        ] {
            let report = sample_report(light);
            let (svg, w, h) = build_diagnosis_svg(&report, "Microsoft YaHei UI").expect("svg ok");
            assert!((w - CARD_LOGICAL_WIDTH).abs() < 1e-3);
            assert!(h > 600.0);
            assert!(svg.contains("Test &lt;Game&gt; &amp; Demo"));
            assert!(svg.contains("帧生成: 已开启"));
            assert!(svg.contains("未提供"));
            assert!(svg.contains("7956 MiB"));
            assert!(svg.contains("15583 MiB RAM"));
        }
    }

    #[test]
    fn rejects_unsanitized_personal_paths_before_rendering() {
        let mut report = sample_report(SeverityLight::Red);
        report.game_name = r"C:\Users\Alice\Games\secret.exe".to_owned();
        let err = build_diagnosis_svg(&report, "Microsoft YaHei UI").unwrap_err();
        assert!(matches!(err, RenderError::UnsanitizedContent { .. }));
    }
}
