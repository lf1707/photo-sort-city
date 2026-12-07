use crate::plan::{ActionKind, BuiltPlan, PlanAction};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use std::fs::{self, File};
use std::io::copy;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Success,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunLogLevel {
    Info,
    Warning,
    Error,
}

impl RunLogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}

pub trait RunObserver {
    fn progress(&mut self, completed: usize, total: usize, current: &Path);
    fn log(&mut self, level: RunLogLevel, message: &str);
}

#[derive(Debug, Serialize)]
struct RunRecord {
    source: PathBuf,
    target: PathBuf,
    action: &'static str,
    status: &'static str,
    error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RunResult {
    pub completed: usize,
    pub failed: usize,
    pub cancelled: bool,
}

#[derive(Default)]
pub struct RunContext<'a> {
    pub cancel: Option<&'a AtomicBool>,
    pub observer: Option<&'a mut dyn RunObserver>,
    pub log_path: Option<PathBuf>,
    pub manifest_path: Option<PathBuf>,
}

pub fn run_plan(plan: &BuiltPlan, mut context: RunContext<'_>) -> anyhow::Result<RunResult> {
    let mut result = RunResult::default();
    let mut records = Vec::new();
    let total = plan.actions.len();
    let mut logger = RunLogger::new(context.log_path.as_deref())?;
    logger.info(&format!("{} {}", crate::strings::RUN_STARTED, total));
    for (index, action) in plan.actions.iter().enumerate() {
        if context
            .cancel
            .is_some_and(|cancel| cancel.load(Ordering::SeqCst))
        {
            result.cancelled = true;
            if let Some(observer) = context.observer.as_deref_mut() {
                observer.log(RunLogLevel::Warning, crate::strings::RUN_CANCELLED);
            }
            records.push(record(action, RunStatus::Cancelled, None));
            logger.info(crate::strings::RUN_CANCELLED);
            break;
        }
        if let Some(observer) = context.observer.as_deref_mut() {
            observer.progress(index, total, &action.source);
        }
        let outcome = match action.kind {
            ActionKind::Skip => Ok(Vec::new()),
            _ => run_action(action),
        };
        match outcome {
            Ok(warnings) => {
                result.completed += 1;
                let message = format!(
                    "{}: {} -> {}",
                    action.kind.label(),
                    action.source.display(),
                    action.target.display()
                );
                logger.info(&message);
                if let Some(observer) = context.observer.as_deref_mut() {
                    observer.log(RunLogLevel::Info, &message);
                    for warning in warnings {
                        logger.warning(&warning);
                        observer.log(RunLogLevel::Warning, &warning);
                    }
                }
                records.push(record(action, RunStatus::Success, None));
            }
            Err(error) => {
                result.failed += 1;
                let message = format!(
                    "{}: {} -> {}: {error}",
                    action.kind.label(),
                    action.source.display(),
                    action.target.display()
                );
                logger.error(&message);
                if let Some(observer) = context.observer.as_deref_mut() {
                    observer.log(RunLogLevel::Error, &message);
                }
                records.push(record(action, RunStatus::Failed, Some(error.to_string())));
            }
        }
    }
    if let Some(observer) = context.observer.as_deref_mut() {
        if !result.cancelled {
            observer.progress(total, total, Path::new(""));
        }
    }
    let manifest_result = write_manifest(&context.manifest_path, &records);
    if let (Some(observer), Err(error)) = (context.observer.as_deref_mut(), manifest_result) {
        let message = format!("{}: {error}", crate::strings::MANIFEST_WRITE_FAILED);
        logger.error(&message);
        observer.log(RunLogLevel::Error, &message);
    }
    logger.info(&format!(
        "{} {} {} {}",
        crate::strings::RUN_FINISHED,
        result.completed,
        crate::strings::RUN_FAILED_COUNT,
        result.failed
    ));
    Ok(result)
}

fn record(action: &PlanAction, status: RunStatus, error: Option<String>) -> RunRecord {
    RunRecord {
        source: action.source.clone(),
        target: action.target.clone(),
        action: action.kind.label(),
        status: status.as_str(),
        error,
    }
}

struct RunLogger {
    file: Option<fs::File>,
    started: chrono::DateTime<Utc>,
}

impl RunLogger {
    fn new(path: Option<&Path>) -> anyhow::Result<Self> {
        let file = if let Some(path) = path {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            Some(
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)?,
            )
        } else {
            None
        };
        Ok(Self {
            file,
            started: Utc::now(),
        })
    }

    fn info(&mut self, message: &str) {
        self.write(RunLogLevel::Info, message);
    }

    fn error(&mut self, message: &str) {
        self.write(RunLogLevel::Error, message);
    }

    fn warning(&mut self, message: &str) {
        self.write(RunLogLevel::Warning, message);
    }

    fn write(&mut self, level: RunLogLevel, message: &str) {
        if self.file.is_none() {
            return;
        }
        let line = format!(
            "{} {} {}\n",
            self.started.to_rfc3339_opts(SecondsFormat::Secs, true),
            level.as_str(),
            message
        );
        if let Some(file) = self.file.as_mut() {
            use std::io::Write;
            let _ = file.write_all(line.as_bytes());
        }
    }
}

fn write_manifest(path: &Option<PathBuf>, records: &[RunRecord]) -> anyhow::Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(
        &temporary,
        serde_json::to_vec_pretty(&serde_json::json!({
            "version": 1,
            "finished_at": Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            "records": records,
        }))?,
    )?;
    fs::rename(&temporary, path)?;
    Ok(())
}

fn run_action(action: &PlanAction) -> anyhow::Result<Vec<String>> {
    transfer(&action.source, &action.target, action.copy)?;
    let mut warnings = Vec::new();
    for sidecar in &action.sidecar_sources {
        let target = match sidecar_target(&action.source, &action.target, sidecar) {
            Ok(target) => target,
            Err(error) => {
                warnings.push(format!(
                    "{}: {}: {error}",
                    crate::strings::EXEC_SIDECAR_FAILED,
                    sidecar.display()
                ));
                continue;
            }
        };
        if let Err(error) = transfer(sidecar, &target, action.copy) {
            warnings.push(format!(
                "{}: {} -> {}: {error}",
                crate::strings::EXEC_SIDECAR_FAILED,
                sidecar.display(),
                target.display()
            ));
        }
    }
    Ok(warnings)
}

fn transfer(source: &Path, target: &Path, copy: bool) -> anyhow::Result<()> {
    if source == target || same_file::is_same_file(source, target).unwrap_or(false) {
        return Ok(());
    }
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!(crate::strings::EXEC_MISSING_PARENT))?;
    fs::create_dir_all(parent)?;
    if target.exists() {
        anyhow::bail!(
            "{}: {}",
            crate::strings::EXEC_TARGET_EXISTS,
            target.display()
        );
    }
    if copy {
        copy_preserving_mtime(source, target)
    } else {
        match fs::rename(source, target) {
            Ok(()) => Ok(()),
            Err(_) => {
                copy_preserving_mtime(source, target)?;
                match fs::remove_file(source) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        let _ = fs::remove_file(target);
                        Err(anyhow::Error::from(error))
                    }
                }
            }
        }
    }
}

fn copy_preserving_mtime(source: &Path, target: &Path) -> anyhow::Result<()> {
    let modified = fs::metadata(source)?.modified()?;
    let temporary = temporary_target(target)?;
    let result = copy_to_temporary(source, &temporary, modified);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return result;
    }
    fs::rename(&temporary, target)?;
    Ok(())
}

fn copy_to_temporary(
    source: &Path,
    temporary: &Path,
    modified: std::time::SystemTime,
) -> anyhow::Result<()> {
    let mut input = File::open(source)?;
    let mut output = File::create(temporary)?;
    copy(&mut input, &mut output)?;
    let file = File::options().write(true).open(temporary)?;
    file.set_times(fs::FileTimes::new().set_modified(modified))?;
    Ok(())
}

fn temporary_target(target: &Path) -> anyhow::Result<PathBuf> {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!(crate::strings::EXEC_MISSING_PARENT))?;
    let index = COUNTER.fetch_add(1, Ordering::SeqCst);
    let file_name = format!("photo_sort_city.tmp-{}-{}", std::process::id(), index);
    Ok(parent.join(file_name))
}

fn sidecar_target(
    media_source: &Path,
    media_target: &Path,
    sidecar: &Path,
) -> anyhow::Result<PathBuf> {
    let source_name = media_source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| anyhow::anyhow!(crate::strings::PLAN_INVALID_PATH))?;
    let sidecar_name = sidecar
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| anyhow::anyhow!(crate::strings::PLAN_INVALID_PATH))?;
    let source_stem = crate::plan::file_stem(media_source);
    let target_stem = crate::plan::file_stem(media_target);
    let target_extension = crate::plan::extension(media_target);
    let (target, full_name, suffix) = if let Some(suffix) = sidecar_name.strip_prefix(source_name) {
        let target_name = media_target
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| anyhow::anyhow!(crate::strings::PLAN_INVALID_PATH))?;
        (
            media_target.with_file_name(format!("{target_name}{suffix}")),
            true,
            suffix.to_string(),
        )
    } else if sidecar_name.starts_with(&source_stem) {
        let sidecar_extension = crate::plan::extension(sidecar);
        (
            media_target.with_file_name(format!("{target_stem}{sidecar_extension}")),
            false,
            sidecar_extension,
        )
    } else {
        anyhow::bail!(crate::strings::EXEC_INVALID_SIDECAR);
    };
    if !target.exists() {
        return Ok(target);
    }
    for index in 1..=9_999 {
        let candidate = if full_name {
            media_target.with_file_name(format!("{target_stem}_{index}{target_extension}{suffix}"))
        } else {
            media_target.with_file_name(format!("{target_stem}_{index}{suffix}"))
        };
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    anyhow::bail!(crate::strings::PLAN_TOO_MANY_NAME_CONFLICTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::PlanAction;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, SystemTime};
    use tempfile::tempdir;

    fn action(
        kind: ActionKind,
        source: PathBuf,
        target: PathBuf,
        copy: bool,
        sidecar_sources: Vec<PathBuf>,
    ) -> PlanAction {
        PlanAction {
            kind,
            source,
            target,
            copy,
            sidecar_sources,
            skip_reason: None,
        }
    }

    #[derive(Default)]
    struct TestObserver {
        progress_calls: usize,
        logs: Vec<String>,
    }

    impl RunObserver for TestObserver {
        fn progress(&mut self, _completed: usize, _total: usize, _current: &Path) {
            self.progress_calls += 1;
        }

        fn log(&mut self, _level: RunLogLevel, message: &str) {
            self.logs.push(message.to_string());
        }
    }

    #[test]
    fn copy_preserves_mtime_and_source() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        let target = dir.path().join("destination").join("source.jpg");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&source, b"photo").unwrap();
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let file = fs::File::options().write(true).open(&source).unwrap();
        file.set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let plan = BuiltPlan {
            actions: vec![action(
                ActionKind::Archive,
                source.clone(),
                target.clone(),
                true,
                Vec::new(),
            )],
            skipped: 0,
            inferred: 0,
        };
        let mut observer = TestObserver::default();
        let result = run_plan(
            &plan,
            RunContext {
                cancel: None,
                observer: Some(&mut observer),
                log_path: None,
                manifest_path: None,
            },
        )
        .unwrap();
        assert_eq!(result.completed, 1);
        assert_eq!(observer.progress_calls, 2);
        assert!(observer
            .logs
            .iter()
            .any(|message| message.contains("source.jpg -> ")));
        assert!(source.exists());
        assert_eq!(fs::read(&source).unwrap(), b"photo");
        assert_eq!(fs::metadata(&target).unwrap().modified().unwrap(), modified);
    }

    #[test]
    fn moving_does_not_silently_overwrite() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        let target = dir.path().join("target.jpg");
        fs::write(&source, b"source").unwrap();
        fs::write(&target, b"target").unwrap();
        let plan = BuiltPlan {
            actions: vec![action(
                ActionKind::Archive,
                source.clone(),
                target.clone(),
                false,
                Vec::new(),
            )],
            skipped: 0,
            inferred: 0,
        };
        let result = run_plan(&plan, RunContext::default()).unwrap();
        assert_eq!(result.failed, 1);
        assert!(source.exists());
        assert_eq!(fs::read(&target).unwrap(), b"target");
    }

    #[test]
    fn sidecars_move_with_full_filename_and_do_not_overwrite() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("IMG_0002.dng");
        let sidecar = dir.path().join("IMG_0002.dng.xmp");
        let target = dir.path().join("target").join("2026").join("IMG_0002.dng");
        let existing_sidecar = target.with_file_name("IMG_0002.dng.xmp");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&source, b"photo").unwrap();
        fs::write(&sidecar, b"new-sidecar").unwrap();
        fs::write(&existing_sidecar, b"existing-sidecar").unwrap();
        let plan = BuiltPlan {
            actions: vec![action(
                ActionKind::Archive,
                source,
                target,
                false,
                vec![sidecar],
            )],
            skipped: 0,
            inferred: 0,
        };
        let result = run_plan(&plan, RunContext::default()).unwrap();
        assert_eq!(result.completed, 1);
        assert_eq!(fs::read(&existing_sidecar).unwrap(), b"existing-sidecar");
        assert!(dir.path().join("target/2026/IMG_0002_1.dng.xmp").is_file());
        assert_eq!(
            fs::read(dir.path().join("target/2026/IMG_0002_1.dng.xmp")).unwrap(),
            b"new-sidecar"
        );
    }

    #[test]
    fn sidecar_failure_after_media_transfer_is_a_warning_not_action_failure() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("photo.jpg");
        let target = dir.path().join("target/photo.jpg");
        let missing_sidecar = dir.path().join("missing.xmp");
        fs::write(&source, b"photo").unwrap();
        let plan = BuiltPlan {
            actions: vec![action(
                ActionKind::Archive,
                source,
                target,
                true,
                vec![missing_sidecar],
            )],
            skipped: 0,
            inferred: 0,
        };
        let result = run_plan(&plan, RunContext::default()).unwrap();
        assert_eq!(result.completed, 1);
        assert_eq!(result.failed, 0);
    }

    #[test]
    fn failed_copy_removes_its_temporary_file() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("unreadable.jpg");
        let target = dir.path().join("target.jpg");
        fs::write(&source, b"photo").unwrap();
        let mut permissions = fs::metadata(&source).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o000);
        }
        fs::set_permissions(&source, permissions).unwrap();
        let result = copy_preserving_mtime(&source, &target);
        #[cfg(unix)]
        assert!(result.is_err());
        let leftovers = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("photo_sort_city.tmp")
            })
            .count();
        assert_eq!(leftovers, 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&source).unwrap().permissions();
            permissions.set_mode(0o644);
            fs::set_permissions(&source, permissions).unwrap();
        }
    }

    #[test]
    fn cancellation_stops_between_files_and_manifest_is_written() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("source.jpg");
        let target = dir.path().join("target.jpg");
        fs::write(&source, b"source").unwrap();
        let cancel = AtomicBool::new(true);
        let plan = BuiltPlan {
            actions: vec![action(
                ActionKind::Archive,
                source.clone(),
                target.clone(),
                true,
                Vec::new(),
            )],
            skipped: 0,
            inferred: 0,
        };
        let manifest = dir.path().join("manifest.json");
        let result = run_plan(
            &plan,
            RunContext {
                cancel: Some(&cancel),
                observer: None,
                log_path: None,
                manifest_path: Some(manifest.clone()),
            },
        )
        .unwrap();
        assert!(result.cancelled);
        assert_eq!(result.completed, 0);
        assert!(source.exists());
        assert!(!target.exists());
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(text.contains("\"status\": \"cancelled\""));
    }

    #[test]
    fn cancellation_after_one_file_leaves_the_rest_for_rescan() {
        use crate::{config::Settings, pipeline, plan::ArchiveOptions};

        struct CancelAfterFirst<'a> {
            cancel: &'a AtomicBool,
            seen: bool,
        }

        impl RunObserver for CancelAfterFirst<'_> {
            fn progress(&mut self, completed: usize, _total: usize, _current: &Path) {
                if completed == 0 && !self.seen {
                    self.seen = true;
                    self.cancel.store(true, Ordering::SeqCst);
                }
            }

            fn log(&mut self, _level: RunLogLevel, _message: &str) {}
        }

        let dir = tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("first.jpg"), b"first").unwrap();
        fs::write(source.join("second.jpg"), b"second").unwrap();
        let options = ArchiveOptions {
            use_mtime: true,
            offline: true,
            ..ArchiveOptions::default()
        };
        let initial =
            pipeline::build_archive(&source, &target, &options, &Settings::default()).unwrap();
        assert_eq!(initial.actions.len(), 2);
        let first_target = initial.actions[0].target.clone();
        let cancel = AtomicBool::new(false);
        let mut observer = CancelAfterFirst {
            cancel: &cancel,
            seen: false,
        };
        let result = run_plan(
            &initial,
            RunContext {
                cancel: Some(&cancel),
                observer: Some(&mut observer),
                log_path: None,
                manifest_path: None,
            },
        )
        .unwrap();
        assert_eq!(result.completed, 1);
        assert!(result.cancelled);
        assert!(first_target.is_file());
        assert_eq!(fs::read(&first_target).unwrap(), b"first");
        assert!(source.join("second.jpg").is_file());

        let resumed =
            pipeline::build_archive(&source, &target, &options, &Settings::default()).unwrap();
        assert_eq!(resumed.actions.len(), 1);
        assert_eq!(resumed.actions[0].source, source.join("second.jpg"));
        let result = run_plan(&resumed, RunContext::default()).unwrap();
        assert_eq!(result.completed, 1);
        assert_eq!(fs::read(&resumed.actions[0].target).unwrap(), b"second");
    }
}
