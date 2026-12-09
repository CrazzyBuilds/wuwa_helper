//! CLI entry point for `wuwa-bench`: offline screenshot regression runner, single-image inspector,
//! and ordered video-frame directory replay tool.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use wuwa_bench::{
    endgame_mode_from_str, evaluate_case, hud_profile_from_str, import_box_frames_dir,
    inspect_frame, load_default_dataset, load_frame_from_path, replay_frames_dir_with_inputs,
    BenchCaseReport, BenchSuite, TesseractCliOcrEngine,
};
use wuwa_capture::platform::default_ocr_engine;
use wuwa_capture::ports::OcrEngine;
use wuwa_domain::telemetry::EndgameMode;

enum CliCommand {
    Help,
    RunSuite {
        fixtures_dir: PathBuf,
        use_tesseract: bool,
        profile_override: Option<String>,
    },
    Inspect {
        image_path: PathBuf,
        use_tesseract: bool,
        profile_override: Option<String>,
        mode: Option<EndgameMode>,
    },
    ReplayDir {
        frames_dir: PathBuf,
        inputs_path: Option<PathBuf>,
        mode: EndgameMode,
        fps: u32,
        use_tesseract: bool,
        profile_override: Option<String>,
    },
    ImportBox {
        frames_dir: PathBuf,
        use_tesseract: bool,
        profile_override: Option<String>,
    },
}

fn print_usage() {
    eprintln!(
        "\
wuwa-bench — Offline CV/OCR regression & video-frame replay CLI

USAGE:
    wuwa-bench <fixtures_dir> [--tesseract] [--profile 16:9|21:9]
    wuwa-bench --inspect <image_path> [--tesseract] [--profile 16:9|21:9] [--mode toa|whiwa]
    wuwa-bench --replay-dir <frames_dir> [--inputs <inputs.json>] [--mode toa|whiwa] [--fps 2] [--tesseract] [--profile 16:9|21:9]
    wuwa-bench --import-box <frames_dir> [--tesseract] [--profile 16:9|21:9]"
    );
}

fn parse_args(args: &[String]) -> Result<CliCommand, String> {
    if args.is_empty() {
        return Err("missing arguments (pass --help for usage)".to_string());
    }

    let mut inspect_path: Option<PathBuf> = None;
    let mut replay_dir: Option<PathBuf> = None;
    let mut import_box_dir: Option<PathBuf> = None;
    let mut inputs_path: Option<PathBuf> = None;
    let mut fixtures_dir: Option<PathBuf> = None;
    let mut use_tesseract = false;
    let mut profile_override: Option<String> = None;
    let mut mode: Option<EndgameMode> = None;
    let mut fps: u32 = 2;

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--tesseract" => {
                use_tesseract = true;
                i += 1;
            }
            "--profile" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--profile requires a value ('16:9' or '21:9')".to_string())?;
                profile_override = Some(value.clone());
                i += 2;
            }
            "--mode" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--mode requires a value ('toa' or 'whiwa')".to_string())?;
                mode = Some(endgame_mode_from_str(value)?);
                i += 2;
            }
            "--fps" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--fps requires a positive integer".to_string())?;
                fps = value.parse::<u32>().map_err(|_| {
                    format!("invalid --fps value '{value}' (expected integer >= 1)")
                })?;
                if fps == 0 {
                    return Err("--fps must be >= 1".to_string());
                }
                i += 2;
            }
            "--inspect" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--inspect requires an image path".to_string())?;
                inspect_path = Some(PathBuf::from(value));
                i += 2;
            }
            "--replay-dir" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--replay-dir requires a frames directory path".to_string())?;
                replay_dir = Some(PathBuf::from(value));
                i += 2;
            }
            "--import-box" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--import-box requires a frames directory path".to_string())?;
                import_box_dir = Some(PathBuf::from(value));
                i += 2;
            }
            "--inputs" => {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| "--inputs requires a JSON file path".to_string())?;
                inputs_path = Some(PathBuf::from(value));
                i += 2;
            }
            other if other.starts_with('-') => {
                return Err(format!("unrecognized flag '{other}'"));
            }
            positional => {
                if fixtures_dir.is_some() {
                    return Err(format!("unexpected positional argument '{positional}'"));
                }
                fixtures_dir = Some(PathBuf::from(positional));
                i += 1;
            }
        }
    }

    if let Some(image_path) = inspect_path {
        return Ok(CliCommand::Inspect {
            image_path,
            use_tesseract,
            profile_override,
            mode,
        });
    }

    if let Some(frames_dir) = replay_dir {
        return Ok(CliCommand::ReplayDir {
            frames_dir,
            inputs_path,
            mode: mode.unwrap_or(EndgameMode::Toa),
            fps,
            use_tesseract,
            profile_override,
        });
    }

    if let Some(frames_dir) = import_box_dir {
        return Ok(CliCommand::ImportBox {
            frames_dir,
            use_tesseract,
            profile_override,
        });
    }

    if let Some(fixtures_dir) = fixtures_dir {
        return Ok(CliCommand::RunSuite {
            fixtures_dir,
            use_tesseract,
            profile_override,
        });
    }

    Err(
        "specify <fixtures_dir>, --inspect <image_path>, --replay-dir <frames_dir>, or --import-box <frames_dir>"
            .to_string(),
    )
}

fn resolve_ocr_engine(use_tesseract: bool) -> Result<(Option<Box<dyn OcrEngine>>, bool), String> {
    if use_tesseract {
        if !TesseractCliOcrEngine::is_available() {
            return Err(
                "--tesseract was requested, but 'tesseract' binary was not found on PATH"
                    .to_string(),
            );
        }
        return Ok((Some(Box::new(TesseractCliOcrEngine::new())), true));
    }

    match default_ocr_engine() {
        Ok(engine) => Ok((Some(engine), true)),
        Err(_) => Ok((None, false)),
    }
}

fn run_suite(
    fixtures_dir: &Path,
    use_tesseract: bool,
    profile_override: Option<&str>,
) -> Result<ExitCode, String> {
    let manifest_path = fixtures_dir.join("expected.json");
    let raw_manifest = fs::read_to_string(&manifest_path).map_err(|err| {
        format!(
            "failed to read suite manifest '{}': {err}",
            manifest_path.display()
        )
    })?;
    let suite: BenchSuite = serde_json::from_str(&raw_manifest)
        .map_err(|err| format!("failed to parse '{}': {err}", manifest_path.display()))?;

    let effective_profile_name = profile_override.or(suite.profile.as_deref());
    let profile = hud_profile_from_str(effective_profile_name)?;
    let dataset = load_default_dataset()?;
    let (ocr_engine, ocr_available) = resolve_ocr_engine(use_tesseract)?;

    println!(
        "wuwa-bench suite: {} ({} cases, profile: {}, OCR: {})",
        fixtures_dir.display(),
        suite.cases.len(),
        profile.name,
        if ocr_available {
            if use_tesseract {
                "tesseract"
            } else {
                "native"
            }
        } else {
            "unavailable (CV-only)"
        }
    );
    println!("{}", "-".repeat(78));

    let mut reports: Vec<BenchCaseReport> = Vec::with_capacity(suite.cases.len());
    for case in &suite.cases {
        let image_path = fixtures_dir.join(&case.file);
        let report = match load_frame_from_path(&image_path, 0) {
            Ok(frame) => {
                let observation = inspect_frame(
                    &frame,
                    &profile,
                    ocr_engine.as_deref(),
                    ocr_available,
                    &dataset,
                    case.mode,
                );
                evaluate_case(case, &observation, ocr_available)
            }
            Err(err) => BenchCaseReport {
                file: case.file.clone(),
                label: case.label.clone(),
                passed: false,
                failures: vec![err],
                skipped_ocr_checks: 0,
                notes: Vec::new(),
            },
        };

        let status = if report.passed { "PASS" } else { "FAIL" };
        let title = report.label.as_deref().map_or_else(
            || report.file.clone(),
            |lbl| format!("{} ({lbl})", report.file),
        );
        let skip_suffix = if report.skipped_ocr_checks > 0 {
            format!(" [SKIP_OCR: {}]", report.skipped_ocr_checks)
        } else {
            String::new()
        };
        println!("[{status}] {title}{skip_suffix}");
        for note in &report.notes {
            println!("       note: {note}");
        }
        for failure in &report.failures {
            println!("       mismatch: {failure}");
        }
        reports.push(report);
    }

    let total = reports.len();
    let passed = reports.iter().filter(|r| r.passed).count();
    let failed = total.saturating_sub(passed);
    let skipped_ocr: usize = reports.iter().map(|r| r.skipped_ocr_checks).sum();

    println!("{}", "-".repeat(78));
    println!("Summary: {passed}/{total} passed, {failed} failed, {skipped_ocr} OCR checks skipped");

    if failed == 0 {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

fn run_inspect(
    image_path: &Path,
    use_tesseract: bool,
    profile_override: Option<&str>,
    mode: Option<EndgameMode>,
) -> Result<ExitCode, String> {
    let profile = hud_profile_from_str(profile_override)?;
    let dataset = load_default_dataset()?;
    let (ocr_engine, ocr_available) = resolve_ocr_engine(use_tesseract)?;
    let frame = load_frame_from_path(image_path, 0)?;

    let observation = inspect_frame(
        &frame,
        &profile,
        ocr_engine.as_deref(),
        ocr_available,
        &dataset,
        mode,
    );
    let json = serde_json::to_string_pretty(&observation)
        .map_err(|err| format!("failed to serialize observation: {err}"))?;
    println!("{json}");
    Ok(ExitCode::SUCCESS)
}

fn run_replay(
    frames_dir: &Path,
    inputs_path: Option<&Path>,
    mode: EndgameMode,
    fps: u32,
    use_tesseract: bool,
    profile_override: Option<&str>,
) -> Result<ExitCode, String> {
    let profile = hud_profile_from_str(profile_override)?;
    let (ocr_engine, ocr_available) = resolve_ocr_engine(use_tesseract)?;

    let (effective_inputs, inputs_label) = match inputs_path {
        Some(path) => (Some(path.to_path_buf()), path.display().to_string()),
        None => {
            let candidate = frames_dir.join("inputs.json");
            if candidate.is_file() {
                let label = format!("{} (auto)", candidate.display());
                (Some(candidate), label)
            } else {
                (None, "none".to_string())
            }
        }
    };

    let report = replay_frames_dir_with_inputs(
        frames_dir,
        effective_inputs.as_deref(),
        mode,
        fps,
        &profile,
        ocr_engine.as_deref(),
    )?;

    println!(
        "wuwa-bench replay: {} (mode: {:?}, fps: {}, profile: {}, OCR: {}, inputs: {})",
        frames_dir.display(),
        report.mode,
        fps,
        profile.name,
        if ocr_available { "active" } else { "CV-only" },
        inputs_label,
    );
    println!("{}", "-".repeat(78));
    println!("Stage        : {}", report.floor_name);
    println!("Verdict      : {:?}", report.verdict);
    println!("Duration     : {:.2}s", report.duration_secs);
    println!("Boss HP Rem. : {:.1}%", report.boss_hp_remaining_pct);
    println!("Observed DPS : {:.0}", report.observed_dps);
    if let Some(ref whiwa) = report.whiwa_summary {
        println!(
            "WhiWa Score  : {} pts (Grade {}, {:.1} pts/s, projected {} pts)",
            whiwa.final_score, whiwa.grade, whiwa.points_per_sec, whiwa.projected_score
        );
    }
    if report.total_inputs > 0 {
        let inp = &report.input_summary;
        println!(
            "Inputs       : {} total ({:.1} APM | swaps: {}, skills: {}, libs: {}, echoes: {}, dodges: {})",
            inp.total_inputs,
            inp.actions_per_minute,
            inp.swap_count,
            inp.skill_count,
            inp.liberation_count,
            inp.echo_count,
            inp.dodge_count,
        );
    }
    if let Some(avg_rot) = report.measured_avg_rotation_secs {
        println!(
            "Avg Rotation : {:.2}s (cycles: {})",
            avg_rot,
            report.rotation_cycles.len()
        );
    } else if !report.rotation_cycles.is_empty() {
        println!("Rotations    : {} cycles", report.rotation_cycles.len());
    }
    if !report.field_shares.is_empty() {
        let breakdown = report
            .field_shares
            .iter()
            .map(|s| {
                format!(
                    "{} {:.1}s ({:.1}%)",
                    s.member_name, s.total_secs, s.share_pct
                )
            })
            .collect::<Vec<_>>()
            .join(" | ");
        println!("Field-Time   : {breakdown}");
    }
    if let Some(ref concerto) = report.concerto_summary {
        println!(
            "Concerto     : {}/{} Outro-ready swaps ({:.1}%, avg {:.1}%, peak {:.1}%)",
            concerto.outro_ready_swaps,
            concerto.total_swaps,
            concerto.outro_efficiency_pct,
            concerto.avg_concerto_at_swap_pct,
            concerto.peak_concerto_pct,
        );
    }
    println!("Summary      : {}", report.summary_message);
    if !report.findings.is_empty() {
        println!("Findings     : {}", report.findings.len());
        for finding in &report.findings {
            println!(
                "  - [{}/{:?}] {}",
                finding.severity, finding.kind, finding.message
            );
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn run_import_box(
    frames_dir: &Path,
    use_tesseract: bool,
    profile_override: Option<&str>,
) -> Result<ExitCode, String> {
    let profile = hud_profile_from_str(profile_override)?;
    let dataset = load_default_dataset()?;
    let (ocr_engine, _ocr_available) = resolve_ocr_engine(use_tesseract)?;

    let summary = import_box_frames_dir(frames_dir, &profile, ocr_engine.as_deref(), &dataset)?;
    let json = serde_json::to_string_pretty(&summary)
        .map_err(|err| format!("failed to serialize box import summary: {err}"))?;
    println!("{json}");
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("error: {err}");
            print_usage();
            return ExitCode::from(2);
        }
    };

    let outcome = match command {
        CliCommand::Help => {
            print_usage();
            Ok(ExitCode::SUCCESS)
        }
        CliCommand::RunSuite {
            fixtures_dir,
            use_tesseract,
            profile_override,
        } => run_suite(&fixtures_dir, use_tesseract, profile_override.as_deref()),
        CliCommand::Inspect {
            image_path,
            use_tesseract,
            profile_override,
            mode,
        } => run_inspect(
            &image_path,
            use_tesseract,
            profile_override.as_deref(),
            mode,
        ),
        CliCommand::ReplayDir {
            frames_dir,
            inputs_path,
            mode,
            fps,
            use_tesseract,
            profile_override,
        } => run_replay(
            &frames_dir,
            inputs_path.as_deref(),
            mode,
            fps,
            use_tesseract,
            profile_override.as_deref(),
        ),
        CliCommand::ImportBox {
            frames_dir,
            use_tesseract,
            profile_override,
        } => run_import_box(&frames_dir, use_tesseract, profile_override.as_deref()),
    };

    match outcome {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(1)
        }
    }
}
