use crate::{config, dtprep, exec, meta, pipeline, plan, scan, strings};
use chrono::Utc;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

pub fn run(args: Vec<String>) -> i32 {
    if args.is_empty() {
        #[cfg(feature = "gui")]
        return crate::gui::run();
        #[cfg(not(feature = "gui"))]
        {
            eprintln!("{}", strings::GUI_NOT_COMPILED);
            return 2;
        }
    }
    if args[0] == "--version" || args[0] == "-V" {
        println!("{} {}", env!("CARGO_PKG_NAME"), app_version());
        return 0;
    }
    if args[0] == "--help" || args[0] == "-h" {
        print_help();
        return 0;
    }
    if args[0] == "--gui" {
        #[cfg(feature = "gui")]
        {
            use std::io::IsTerminal;
            if std::io::stdout().is_terminal() {
                return crate::gui::run();
            }
            eprintln!("{}", strings::GUI_HEADLESS);
            return 1;
        }
        #[cfg(not(feature = "gui"))]
        {
            eprintln!("{}", strings::GUI_NOT_COMPILED);
            return 2;
        }
    }
    let loaded = config::load_settings();
    let mut settings = loaded.settings;
    config::apply_shell_keys(&mut settings);
    if loaded.config_corrupt {
        eprintln!("{}", strings::CLI_CONFIG_CORRUPT);
    }
    match parse(args, &settings) {
        Ok((command, effective)) => execute(command, effective).unwrap_or_else(|error| {
            eprintln!("{}", strings::cli_error(&error));
            1
        }),
        Err(error) => {
            eprintln!("{}", strings::cli_parameter_error(&error));
            print_help();
            2
        }
    }
}

pub fn app_version() -> &'static str {
    option_env!("APP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn print_help() {
    println!(
        "{} {}\n\n{}",
        env!("CARGO_PKG_NAME"),
        app_version(),
        strings::CLI_HELP
    );
}

pub enum Command {
    Archive {
        source: PathBuf,
        target: PathBuf,
        options: plan::ArchiveOptions,
        dt_prep: bool,
        dt_mode: dtprep::DtPrepMode,
        dry_run: bool,
    },
    Dedup {
        root: PathBuf,
        dry_run: bool,
    },
    DtPrep {
        root: PathBuf,
        mode: dtprep::DtPrepMode,
    },
    MetaDump {
        root: PathBuf,
    },
}

fn parse(
    args: Vec<String>,
    settings: &config::Settings,
) -> anyhow::Result<(Command, config::Settings)> {
    let mut arguments = args.into_iter();
    let first = arguments
        .next()
        .ok_or_else(|| anyhow::anyhow!(strings::CLI_MISSING_COMMAND))?;
    let command = if matches!(first.as_str(), "dedup" | "dt-prep" | "meta-dump") {
        first.clone()
    } else {
        if first.starts_with("--") {
            anyhow::bail!("{}", strings::cli_unknown_option(&first));
        }
        String::from("archive")
    };
    let mut positional = Vec::new();
    if command == "archive" {
        positional.push(first);
    }
    let mut dry_run = false;
    // CLI intentionally defaults to move for Python-script parity; only the GUI
    // seeds copy from settings.archive.copy.
    let mut copy = false;
    let mut infer_city = settings.archive.infer_city;
    let mut infer_hours = settings.archive.infer_hours;
    let mut use_mtime = settings.archive.use_mtime;
    let mut offline = settings.archive.offline;
    let mut sidecars = settings.archive.sidecars;
    let mut dt_prep = false;
    let mut dt_mode = settings.archive.dt_mode;
    let mut converter = settings.archive.converter.clone();
    let mut proxy_mode = None;
    let mut proxy_url = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--dry-run" => {
                require_command(&command, &["archive", "dedup"], "--dry-run")?;
                dry_run = true;
            }
            "--copy" => {
                require_command(&command, &["archive"], "--copy")?;
                copy = true;
            }
            "--move" => {
                require_command(&command, &["archive"], "--move")?;
                copy = false;
            }
            "--infer-city" => {
                require_command(&command, &["archive", "dedup"], "--infer-city")?;
                infer_city = true;
                if let Some(value) = arguments.clone().next() {
                    if let Ok(hours) = value.parse::<f64>() {
                        infer_hours = hours;
                        arguments.next();
                    }
                }
            }
            "--no-infer-city" => {
                require_command(&command, &["archive", "dedup"], "--no-infer-city")?;
                infer_city = false;
            }
            "--mtime" => {
                require_command(&command, &["archive"], "--mtime")?;
                use_mtime = true;
            }
            "--offline" => {
                require_command(&command, &["archive", "dedup"], "--offline")?;
                offline = true;
            }
            "--sidecars" => {
                require_command(&command, &["archive"], "--sidecars")?;
                sidecars = true;
            }
            "--dt-prep" => {
                require_command(&command, &["archive"], "--dt-prep")?;
                dt_prep = true;
            }
            "--dt-prep-mode" => {
                dt_mode = arguments
                    .next()
                    .ok_or_else(|| anyhow::anyhow!(strings::CLI_MISSING_DTPREP_MODE))?
                    .parse()?
            }
            "--dt-converter" => {
                converter = PathBuf::from(
                    arguments
                        .next()
                        .ok_or_else(|| anyhow::anyhow!(strings::CLI_MISSING_CONVERTER))?,
                )
            }
            "--proxy-mode" => {
                proxy_mode = Some(
                    arguments
                        .next()
                        .ok_or_else(|| anyhow::anyhow!(strings::CLI_MISSING_PROXY_MODE))?
                        .parse()?,
                )
            }
            "--proxy-url" => {
                proxy_url = Some(
                    arguments
                        .next()
                        .ok_or_else(|| anyhow::anyhow!(strings::CLI_MISSING_PROXY_URL))?,
                )
            }
            value if value.starts_with("--") => {
                anyhow::bail!("{}", strings::cli_unknown_option(value))
            }
            value => positional.push(value.to_string()),
        }
    }
    let mut proxy = settings.proxy.clone();
    if let Some(mode) = proxy_mode {
        proxy.mode = mode;
    }
    if let Some(url) = proxy_url {
        proxy.custom_url = url;
        if proxy_mode.is_none() {
            proxy.mode = config::ProxyMode::Custom;
        }
    }
    let mut effective = settings.clone();
    effective.proxy = proxy;
    effective.archive.offline = offline;
    effective.archive.dt_mode = dt_mode;
    effective.archive.converter = converter;
    match command.as_str() {
        "dedup" => Ok((
            Command::Dedup {
                root: only_path(&positional)?,
                dry_run,
            },
            effective,
        )),
        "dt-prep" => Ok((
            Command::DtPrep {
                root: only_path(&positional)?,
                mode: dt_mode,
            },
            effective,
        )),
        "meta-dump" => Ok((
            Command::MetaDump {
                root: only_path(&positional)?,
            },
            effective,
        )),
        _ => {
            if positional.len() != 2 {
                anyhow::bail!(strings::CLI_ARCHIVE_PATHS);
            }
            let options = plan::ArchiveOptions {
                copy,
                infer_city,
                infer_hours,
                use_mtime,
                offline,
                sidecars,
            };
            Ok((
                Command::Archive {
                    source: PathBuf::from(positional[0].clone()),
                    target: PathBuf::from(positional[1].clone()),
                    options,
                    dt_prep,
                    dt_mode,
                    dry_run,
                },
                effective,
            ))
        }
    }
}

fn only_path(values: &[String]) -> anyhow::Result<PathBuf> {
    if values.len() != 1 {
        anyhow::bail!(strings::CLI_ONE_DIRECTORY);
    }
    Ok(PathBuf::from(&values[0]))
}

fn require_command(command: &str, allowed: &[&str], option: &str) -> anyhow::Result<()> {
    if allowed.contains(&command) {
        Ok(())
    } else {
        anyhow::bail!("{}", strings::cli_option_not_supported(option, command))
    }
}

fn execute(command: Command, settings: config::Settings) -> anyhow::Result<i32> {
    match command {
        Command::MetaDump { root } => run_meta_dump(&root),
        Command::DtPrep { root, mode } => {
            let converter = dtprep::AdobeDngConverter::new(settings.archive.converter.clone());
            let cancel = AtomicBool::new(false);
            let result = dtprep::prepare(&root, &root, mode, &converter, None, Some(&cancel))?;
            println!(
                "{}",
                strings::cli_dtprep_result(result.processed, result.skipped, result.failed)
            );
            Ok(if result.failed == 0 && !result.cancelled {
                0
            } else {
                1
            })
        }
        Command::Archive {
            source,
            target,
            options,
            dt_prep,
            dt_mode,
            dry_run,
        } => {
            let built = pipeline::build_archive(&source, &target, &options, &settings)?;
            if dry_run {
                print_plan(&built);
                return Ok(0);
            }
            let mut failures = Vec::new();
            let (run, log_path, manifest_path) = run_with_manifest(&built, &mut failures)?;
            print_failures(&failures);
            println!(
                "{}\n{}",
                strings::cli_path_label(strings::RUN_LOG, &log_path),
                strings::cli_path_label(strings::RUN_MANIFEST, &manifest_path)
            );
            let mut failure_count = run.failed + usize::from(run.cancelled);
            if dt_prep && !run.cancelled {
                let converter = dtprep::AdobeDngConverter::new(settings.archive.converter.clone());
                let cancel = AtomicBool::new(false);
                let prepared =
                    dtprep::prepare(&target, &target, dt_mode, &converter, None, Some(&cancel))?;
                println!(
                    "{}",
                    strings::cli_dtprep_result(
                        prepared.processed,
                        prepared.skipped,
                        prepared.failed
                    )
                );
                failure_count += prepared.failed;
            }
            Ok(if failure_count == 0 { 0 } else { 1 })
        }
        Command::Dedup { root, dry_run } => {
            let built = pipeline::build_dedup(&root, &settings)?;
            if dry_run {
                print_plan(&built);
                return Ok(0);
            }
            let mut failures = Vec::new();
            let (run, log_path, manifest_path) = run_with_manifest(&built, &mut failures)?;
            print_failures(&failures);
            println!(
                "{}\n{}",
                strings::cli_path_label(strings::RUN_LOG, &log_path),
                strings::cli_path_label(strings::RUN_MANIFEST, &manifest_path)
            );
            Ok(if run.failed == 0 && !run.cancelled {
                0
            } else {
                1
            })
        }
    }
}

fn run_with_manifest(
    built: &plan::BuiltPlan,
    errors: &mut Vec<String>,
) -> anyhow::Result<(exec::RunResult, PathBuf, PathBuf)> {
    let (log_path, manifest_path) = run_files()?;
    let log_path = log_path.expect("run_files always returns a log path");
    let manifest_path = manifest_path.expect("run_files always returns a manifest path");
    let mut observer = CliFailureObserver {
        messages: Vec::new(),
    };
    let result = exec::run_plan(
        built,
        exec::RunContext {
            cancel: None,
            observer: Some(&mut observer),
            log_path: Some(log_path.clone()),
            manifest_path: Some(manifest_path.clone()),
        },
    )?;
    *errors = observer.messages;
    Ok((result, log_path, manifest_path))
}

struct CliFailureObserver {
    messages: Vec<String>,
}

impl exec::RunObserver for CliFailureObserver {
    fn progress(&mut self, _completed: usize, _total: usize, _current: &std::path::Path) {}

    fn log(&mut self, level: exec::RunLogLevel, message: &str) {
        if level == exec::RunLogLevel::Error {
            self.messages.push(message.to_string());
        }
    }
}

fn print_failures(messages: &[String]) {
    for message in messages {
        eprintln!("{}", strings::cli_failure(message));
    }
}

fn run_files() -> anyhow::Result<(Option<PathBuf>, Option<PathBuf>)> {
    let directory = match config::log_dir() {
        Some(directory) if directory_is_writable(&directory) => directory,
        _ => std::env::temp_dir().join("photo_sort_city"),
    };
    std::fs::create_dir_all(&directory)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let id = std::process::id();
    Ok((
        Some(directory.join(format!("run-{stamp}-{id}.log"))),
        Some(directory.join(format!("run-{stamp}-{id}.json"))),
    ))
}

fn directory_is_writable(directory: &std::path::Path) -> bool {
    if std::fs::create_dir_all(directory).is_err() {
        return false;
    }
    let probe = directory.join(format!("photo_sort_city-write-test-{}", std::process::id()));
    let writable = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    writable
}

fn run_meta_dump(root: &std::path::Path) -> anyhow::Result<i32> {
    let output = collect_meta_dump(root)?;
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(0)
}

fn collect_meta_dump(root: &std::path::Path) -> anyhow::Result<Vec<serde_json::Value>> {
    let files = scan::collect(root, None)?;
    let mut output = Vec::new();
    for path in files {
        let item = meta::read_metadata(&path).ok();
        let datetime = item
            .as_ref()
            .and_then(|item| item.datetime)
            .map(|value| value.format("%Y-%m-%dT%H:%M:%S").to_string());
        output.push(serde_json::json!({
            "path": path,
            "datetime": datetime,
            "datetime_source": item
                .as_ref()
                .map(|item| item.datetime_source.as_str())
                .unwrap_or("none"),
            "lat": item.as_ref().and_then(|item| item.lat),
            "lon": item.as_ref().and_then(|item| item.lon),
            "make": item.as_ref().and_then(|item| item.make.clone()),
            "hdr_headroom": item.as_ref().and_then(|item| item.hdr_headroom),
        }));
    }
    Ok(output)
}

fn print_plan(built: &plan::BuiltPlan) {
    let (hash_failed, no_time) =
        built
            .actions
            .iter()
            .fold((0, 0), |(hash, time), action| match action.skip_reason {
                Some(plan::SkipReason::HashFailed) => (hash + 1, time),
                Some(plan::SkipReason::NoTime) => (hash, time + 1),
                None => (hash, time),
            });
    for action in &built.actions {
        let action_label = match action.skip_reason {
            Some(reason) => format!("{}：{}", action.kind.label(), reason.label()),
            None => action.kind.label().to_string(),
        };
        println!(
            "[{}] {} -> {}",
            action_label,
            display_path(&action.source).display(),
            display_path(&action.target).display()
        );
    }
    if !built.actions.is_empty() {
        println!(
            "{}",
            strings::cli_plan_summary(
                built.actions.len(),
                built.skipped,
                built.inferred,
                built.actions.first().is_some_and(|action| action.copy),
                hash_failed,
                no_time
            )
        );
    }
}

fn display_path(path: &std::path::Path) -> std::path::PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::{collect_meta_dump, parse, Command};
    use crate::config;
    use exif::experimental::Writer;
    use exif::{Field, In, Tag, Value};
    use std::io::Cursor;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn meta_dump_continues_after_an_unreadable_file() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("bad.jpg"), b"not-a-photo").unwrap();

        let fields = vec![
            Field {
                tag: Tag::Make,
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"Apple\0".to_vec()]),
            },
            Field {
                tag: Tag(exif::Context::Exif, 0x9003),
                ifd_num: In::PRIMARY,
                value: Value::Ascii(vec![b"2026:06:09 08:01:02".to_vec()]),
            },
        ];
        let mut writer = Writer::new();
        for field in &fields {
            writer.push_field(field);
        }
        let mut buffer = Cursor::new(Vec::new());
        writer.write(&mut buffer, true).unwrap();
        std::fs::write(dir.path().join("good.jpg"), buffer.into_inner()).unwrap();

        let output = collect_meta_dump(dir.path()).unwrap();
        assert_eq!(output.len(), 2);
        assert_eq!(
            output[0]["path"],
            serde_json::json!(dir.path().join("bad.jpg"))
        );
        assert_eq!(output[0]["datetime"], serde_json::json!(null));
        assert_eq!(output[0]["datetime_source"], serde_json::json!("none"));
        assert_eq!(
            output[1]["path"],
            serde_json::json!(dir.path().join("good.jpg"))
        );
        assert_eq!(output[1]["make"], serde_json::json!("Apple"));
        assert_eq!(
            output[1]["datetime"],
            serde_json::json!("2026-06-09T08:01:02")
        );
    }

    fn empty_settings() -> config::Settings {
        config::Settings::default()
    }

    #[test]
    fn infer_city_accepts_fractional_hours() {
        let args = vec![
            "src".into(),
            "target".into(),
            "--infer-city".into(),
            "1.5".into(),
        ];
        let (command, _) = parse(args, &empty_settings()).unwrap();
        let Command::Archive { options, .. } = command else {
            panic!("expected archive");
        };
        assert_eq!(options.infer_hours, 1.5);
    }

    #[test]
    fn cli_archive_defaults_to_move_and_copy_flag_overrides() {
        let settings = empty_settings();
        assert!(settings.archive.copy);

        let args = vec!["src".into(), "target".into()];
        let (command, _) = parse(args, &settings).unwrap();
        let Command::Archive { options, .. } = command else {
            panic!("expected archive");
        };
        assert!(!options.copy);

        let args = vec!["src".into(), "target".into(), "--copy".into()];
        let (command, _) = parse(args, &settings).unwrap();
        let Command::Archive { options, .. } = command else {
            panic!("expected archive");
        };
        assert!(options.copy);
    }

    #[test]
    fn archive_only_options_are_rejected_by_other_commands() {
        let settings = empty_settings();
        for argument in ["--copy", "--mtime", "--sidecars"] {
            let args = vec!["dedup".into(), "root".into(), argument.into()];
            assert!(parse(args, &settings).is_err(), "{argument} accepted");
        }
        let args = vec![
            "dt-prep".into(),
            "root".into(),
            "--infer-city".into(),
            "1".into(),
        ];
        assert!(parse(args, &settings).is_err());
    }

    #[test]
    fn settings_are_used_for_dedup_city_inference() {
        let mut settings = empty_settings();
        settings.archive.infer_city = false;
        settings.archive.infer_hours = 4.5;
        let (command, effective) = parse(vec!["dedup".into(), "root".into()], &settings).unwrap();
        let Command::Dedup { root, .. } = command else {
            panic!("expected dedup");
        };
        assert_eq!(root, PathBuf::from("root"));
        assert!(!effective.archive.infer_city);
        assert_eq!(effective.archive.infer_hours, 4.5);
    }
}
