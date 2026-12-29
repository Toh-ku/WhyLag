//! Action recommendation generator strictly prioritizing free optimizations over paid upgrades.

use whylag_schema::{
    ActionPriority, ActionRecommendation, BottleneckFinding, BottleneckKind, Confidence, DiskType,
    ReportLocale, StutterCause,
};

use crate::dimension_b::DimensionBResult;

/// Generates an ordered, deduplicated action checklist in the default Simplified Chinese locale.
///
/// Guarantees:
/// - Actions are always ordered `FreeImmediate` -> `MaintenanceOrBackground` -> `HardwareUpgrade`.
/// - `HardwareUpgrade` is never emitted for `D0`, `D1`, `D2`, `D7`, `D8`, or `Confidence::Low`.
#[must_use]
pub fn build_recommendations(
    primary: &BottleneckFinding,
    secondary: Option<&BottleneckFinding>,
    stutters: &DimensionBResult,
    game_disk_type: DiskType,
) -> Vec<ActionRecommendation> {
    build_recommendations_localized(
        primary,
        secondary,
        stutters,
        game_disk_type,
        ReportLocale::ZhCn,
    )
}

/// Generates an ordered, deduplicated action checklist in the requested [`ReportLocale`].
#[must_use]
pub fn build_recommendations_localized(
    primary: &BottleneckFinding,
    secondary: Option<&BottleneckFinding>,
    stutters: &DimensionBResult,
    game_disk_type: DiskType,
    locale: ReportLocale,
) -> Vec<ActionRecommendation> {
    let mut actions = Vec::new();

    add_bottleneck_actions(primary, locale, &mut actions);
    if let Some(sec) = secondary {
        add_bottleneck_actions(sec, locale, &mut actions);
    }
    add_stutter_actions(stutters, game_disk_type, locale, &mut actions);

    // Strip any paid hardware upgrade suggestions when primary diagnosis is non-upgradeable
    // or low-confidence.
    let forbid_upgrade = matches!(
        primary.kind,
        BottleneckKind::IgpuFallback
            | BottleneckKind::FrameRateCapped
            | BottleneckKind::ThermalThrottling
            | BottleneckKind::UnderutilizedHardware
            | BottleneckKind::Balanced
    ) || primary.confidence == Confidence::Low;

    if forbid_upgrade {
        actions.retain(|a| a.priority != ActionPriority::HardwareUpgrade);
    }

    actions.sort_by_key(|a| a.priority);
    dedup_actions(&mut actions);
    actions
}

fn push_action(
    out: &mut Vec<ActionRecommendation>,
    priority: ActionPriority,
    badge: &str,
    detail: impl Into<String>,
) {
    out.push(ActionRecommendation {
        priority,
        badge: badge.to_owned(),
        detail: detail.into(),
    });
}

fn add_bottleneck_actions(
    finding: &BottleneckFinding,
    locale: ReportLocale,
    out: &mut Vec<ActionRecommendation>,
) {
    let allow_upgrade = finding.confidence >= Confidence::Medium;
    if locale.is_english() {
        add_bottleneck_actions_en(finding.kind, allow_upgrade, out);
    } else {
        add_bottleneck_actions_zh(finding.kind, allow_upgrade, out);
    }
}

fn add_bottleneck_actions_zh(
    kind: BottleneckKind,
    allow_upgrade: bool,
    out: &mut Vec<ActionRecommendation>,
) {
    match kind {
        BottleneckKind::IgpuFallback => push_action(
            out,
            ActionPriority::FreeImmediate,
            "免费立即可做",
            "在 Windows「设置 → 系统 → 显示 → 图形」中将该游戏指定为「高性能（独立显卡）」运行，笔记本请同时接通原装电源。",
        ),
        BottleneckKind::FrameRateCapped => push_action(
            out,
            ActionPriority::FreeImmediate,
            "无需折腾",
            "当前已触发垂直同步或帧率上限且运行平稳；如需更高帧率，仅需在游戏设置或显卡驱动中放宽帧率上限。",
        ),
        BottleneckKind::ThermalThrottling => push_action(
            out,
            ActionPriority::MaintenanceOrBackground,
            "优先排查散热",
            "清理风道灰尘、更换老化硅脂、垫高笔记本进风口或开启性能/强冷风扇模式，先解决过热降频再评估是否需要升级。",
        ),
        BottleneckKind::VramSpill => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "免费立即可做",
                "优先调低游戏内【贴图/纹理质量】一档，并关闭高耗显存的光线追踪或超高清材质包。",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "升级参考方向",
                    "当前短板集中在显存容量，若计划升级硬件，优先考虑 12GB 及以上显存的独立显卡。",
                );
            }
        }
        BottleneckKind::RamPaging => {
            push_action(
                out,
                ActionPriority::MaintenanceOrBackground,
                "免费立即可做",
                "游玩前关闭后台多标签浏览器、录屏工具与占内存常驻软件，释放可用物理内存。",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "升级参考方向",
                    "系统物理内存容量不足导致频繁换页，优先扩充内存条（建议双通道 32GB）性价比最高。",
                );
            }
        }
        BottleneckKind::GpuBound => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "免费立即可做",
                "游戏内开启 DLSS / FSR / XeSS 质量档，或适度调低阴影、体积雾与全局光照质量。",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "升级参考方向",
                    "显卡渲染算力为当前主要瓶颈，若预算允许，升级更高算力级别的显卡收益最直接。",
                );
            }
        }
        BottleneckKind::CpuOrMemoryBound => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "免费立即可做",
                "降低阴影/贴图等常规显卡画质对提帧帮助有限；优先调低【人群密度】【视野距离】【物理/模拟细节】，并检查 BIOS 是否开启内存 XMP/EXPO 与双通道。",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "升级参考方向",
                    "当前瓶颈偏向 CPU 与内存子系统，若计划升级，优先考虑单核性能与大容量缓存更强的 CPU 平台（先别急着换显卡）。",
                );
            }
        }
        BottleneckKind::UnderutilizedHardware => push_action(
            out,
            ActionPriority::MaintenanceOrBackground,
            "免费排查建议",
            "检查 Windows 电源计划是否处于节能模式、显卡驱动是否需要更新，并排查游戏自身引擎限制或网络波动（当前无充分证据支持硬件升级）。",
        ),
        BottleneckKind::Balanced => push_action(
            out,
            ActionPriority::FreeImmediate,
            "免费微调",
            "CPU 与显卡当前负载均衡；如需更高帧率，可综合微调画质预设或开启超分辨率技术。",
        ),
    }
}

fn add_bottleneck_actions_en(
    kind: BottleneckKind,
    allow_upgrade: bool,
    out: &mut Vec<ActionRecommendation>,
) {
    match kind {
        BottleneckKind::IgpuFallback => push_action(
            out,
            ActionPriority::FreeImmediate,
            "Free Quick Win",
            "Open Windows Settings -> System -> Display -> Graphics and assign this game to High Performance (discrete GPU). On laptops, also plug in the original AC adapter.",
        ),
        BottleneckKind::FrameRateCapped => push_action(
            out,
            ActionPriority::FreeImmediate,
            "No Action Needed",
            "Frame pacing is already smooth against a frame-rate cap or VSync. Only raise the cap in-game or in your GPU driver if you want higher FPS.",
        ),
        BottleneckKind::ThermalThrottling => push_action(
            out,
            ActionPriority::MaintenanceOrBackground,
            "Check Cooling First",
            "Clean dust from vents/fans, replace aged thermal paste, elevate laptop intake vents, or switch to a higher fan profile. Fix thermal throttling before considering hardware upgrades.",
        ),
        BottleneckKind::VramSpill => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "Free Quick Win",
                "Lower in-game Texture Quality by one tier first, and disable VRAM-heavy Ray Tracing or ultra-HD texture packs.",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "Upgrade Direction",
                    "VRAM capacity is the main bottleneck. If upgrading, prioritize a discrete GPU with at least 12 GB of VRAM.",
                );
            }
        }
        BottleneckKind::RamPaging => {
            push_action(
                out,
                ActionPriority::MaintenanceOrBackground,
                "Free Quick Win",
                "Close memory-heavy browsers, screen recorders, and background resident apps before launching the game to free physical RAM.",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "Upgrade Direction",
                    "System RAM exhaustion is forcing heavy disk paging. Expanding to 32 GB dual-channel RAM offers the highest value upgrade.",
                );
            }
        }
        BottleneckKind::GpuBound => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "Free Quick Win",
                "Enable DLSS / FSR / XeSS in Quality mode, or lower GPU-heavy settings such as Shadows, Volumetric Fog, and Global Illumination.",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "Upgrade Direction",
                    "GPU compute throughput is the primary bottleneck. Upgrading to a faster GPU tier delivers the most direct frame-rate gain.",
                );
            }
        }
        BottleneckKind::CpuOrMemoryBound => {
            push_action(
                out,
                ActionPriority::FreeImmediate,
                "Free Quick Win",
                "Lowering GPU settings like textures/shadows helps little here. Reduce Crowd Density, View Distance, and Simulation Detail, and verify XMP/EXPO and dual-channel RAM in BIOS.",
            );
            if allow_upgrade {
                push_action(
                    out,
                    ActionPriority::HardwareUpgrade,
                    "Upgrade Direction",
                    "The bottleneck leans toward CPU and memory latency. If upgrading, prioritize a CPU platform with stronger single-thread performance and larger cache rather than a GPU swap.",
                );
            }
        }
        BottleneckKind::UnderutilizedHardware => push_action(
            out,
            ActionPriority::MaintenanceOrBackground,
            "Free Checklist",
            "Check that Windows Power Plan is not on Power Saver, update GPU drivers, and inspect game engine limits or network sync. Evidence does not support buying new hardware.",
        ),
        BottleneckKind::Balanced => push_action(
            out,
            ActionPriority::FreeImmediate,
            "Optional Tuning",
            "CPU and GPU load are well balanced. To raise FPS further, adjust overall graphics presets or enable upscaling.",
        ),
    }
}

fn add_stutter_actions(
    stutters: &DimensionBResult,
    game_disk_type: DiskType,
    locale: ReportLocale,
    out: &mut Vec<ActionRecommendation>,
) {
    let en = locale.is_english();
    for item in &stutters.breakdown {
        match item.cause {
            StutterCause::BackgroundProcess => push_action(
                out,
                ActionPriority::MaintenanceOrBackground,
                if en {
                    "Close Background Apps"
                } else {
                    "清理后台干扰"
                },
                if en {
                    format!(
                        "Pause or close background apps competing for CPU or disk I/O ({}).",
                        item.detail
                    )
                } else {
                    format!("游玩前暂停或退出抢占资源的后台程序（{}）。", item.detail)
                },
            ),
            StutterCause::DiskReadLatency => {
                let detail = if game_disk_type == DiskType::Hdd {
                    if en {
                        "Game is installed on a mechanical HDD with severe streaming stutters. Moving the game to an NVMe SSD is strongly recommended."
                    } else {
                        "检测到游戏安装在机械硬盘（HDD）且加载卡顿明显，强烈建议将游戏迁移至 NVMe SSD。"
                    }
                } else if en {
                    "Detected repeated high-latency game drive reads. Keep > 15% free drive space and pause background downloads or antivirus scans."
                } else {
                    "检测到多次游戏盘高延迟读盘，请检查硬盘剩余空间（建议保留 > 15% 空余）及后台下载/杀毒扫描干扰。"
                };
                push_action(
                    out,
                    ActionPriority::MaintenanceOrBackground,
                    if en {
                        "Storage Optimization"
                    } else {
                        "优化硬盘加载"
                    },
                    detail,
                );
            }
            StutterCause::CpuSpikeOrShaderCompile => push_action(
                out,
                ActionPriority::FreeImmediate,
                if en {
                    "Non-Hardware Note"
                } else {
                    "非硬件故障提示"
                },
                if en {
                    "Some stutters match shader compilation or first-time area traversal spikes and typically smooth out after shader caches warm up."
                } else {
                    "部分瞬时卡顿符合首次进入新场景的着色器编译特征，通常在游玩一段时间或等待着色器预编译完成后会自然缓解。"
                },
            ),
            StutterCause::VramSpill | StutterCause::RamPaging | StutterCause::NoHardwareAnomaly => {
            }
        }
    }
}

fn dedup_actions(actions: &mut Vec<ActionRecommendation>) {
    let mut seen = Vec::new();
    actions.retain(|item| {
        if seen.contains(&item.detail) {
            false
        } else {
            seen.push(item.detail.clone());
            true
        }
    });
}
