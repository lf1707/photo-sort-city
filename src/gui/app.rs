use super::{fonts, theme};
use crate::{config, dtprep, exec, geocode, pipeline, plan, sponsor, strings};
use eframe::egui;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Archive,
    Dedup,
    DtPrep,
}

const DIRECTORY_SIDE_BY_SIDE_MIN_WIDTH: f32 = 700.0;
const MODE_CARD_HEADER_OVERLAP_FRACTION: f32 = 0.30;

#[derive(Clone, Debug, PartialEq)]
struct UiArchiveOptions {
    copy: bool,
    infer_city: bool,
    infer_hours: f64,
    use_mtime: bool,
    offline: bool,
    sidecars: bool,
    dt_prep: bool,
    dt_mode: dtprep::DtPrepMode,
    converter: PathBuf,
}

impl Default for UiArchiveOptions {
    fn default() -> Self {
        Self::from(&config::ArchiveSettings::default())
    }
}

impl From<&config::ArchiveSettings> for UiArchiveOptions {
    fn from(settings: &config::ArchiveSettings) -> Self {
        Self {
            copy: settings.copy,
            infer_city: settings.infer_city,
            infer_hours: settings.infer_hours,
            use_mtime: settings.use_mtime,
            offline: settings.offline,
            sidecars: settings.sidecars,
            dt_prep: settings.dt_prep,
            dt_mode: settings.dt_mode,
            converter: settings.converter.clone(),
        }
    }
}

impl UiArchiveOptions {
    fn apply_to(&self, settings: &mut config::ArchiveSettings) {
        settings.copy = self.copy;
        settings.infer_city = self.infer_city;
        settings.infer_hours = self.infer_hours;
        settings.use_mtime = self.use_mtime;
        settings.offline = self.offline;
        settings.sidecars = self.sidecars;
        settings.dt_prep = self.dt_prep;
        settings.dt_mode = self.dt_mode;
        settings.converter = self.converter.clone();
    }
}

fn built_archive_options(options: &UiArchiveOptions, source: &str) -> plan::ArchiveOptions {
    plan::ArchiveOptions {
        copy: options.copy || source_forces_copy(source),
        infer_city: options.infer_city,
        infer_hours: options.infer_hours,
        use_mtime: options.use_mtime,
        offline: options.offline,
        sidecars: options.sidecars,
    }
}

fn archive_prep_dt(mode: Mode, options: &UiArchiveOptions) -> bool {
    mode == Mode::Archive && options.dt_prep
}

fn requested_mode(clicked: Option<Mode>, previous: Mode) -> Option<Mode> {
    clicked.filter(|mode| *mode != previous)
}

fn scan_input_error(mode: Mode, source: &str, target: &str) -> Option<&'static str> {
    let source = if mode == Mode::Archive {
        source
    } else {
        target
    };
    if source.trim().is_empty() {
        Some(strings::GUI_SOURCE_REQUIRED)
    } else if mode == Mode::Archive && target.trim().is_empty() {
        Some(strings::GUI_TARGET_REQUIRED)
    } else {
        None
    }
}

fn scan_inputs_ready(mode: Mode, source: &str, target: &str) -> bool {
    scan_input_error(mode, source, target).is_none()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ModeCardLayout {
    mode: Mode,
    rect: egui::Rect,
    name_rect: Option<egui::Rect>,
    content_rect: Option<egui::Rect>,
}

fn mode_cards() -> [(Mode, &'static str); 3] {
    [
        (Mode::Archive, strings::GUI_MODE_ARCHIVE),
        (Mode::Dedup, strings::GUI_MODE_DEDUP),
        (Mode::DtPrep, strings::GUI_MODE_DTPREP),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UiState {
    Idle,
    Scanning,
    Planned {
        executable_count: usize,
    },
    Confirming {
        executable_count: usize,
    },
    Executing {
        executable_count: usize,
        completed: usize,
        total: usize,
    },
    Finished {
        completed: usize,
        total: usize,
    },
    Cancelled {
        completed: usize,
        total: usize,
    },
    Failed {
        reason: String,
        scan_failed: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UiEvent {
    ScanStarted,
    PlanReady {
        executable_count: usize,
    },
    ConfirmRequested,
    ExecuteStarted,
    ConfirmDeclined,
    Progress {
        completed: usize,
        total: usize,
        current: String,
    },
    Done {
        completed: usize,
        total: usize,
        failed: bool,
    },
    Cancelled {
        completed: usize,
        total: usize,
    },
    Error {
        reason: String,
        scan_failed: bool,
    },
    ModeSwitched,
}

struct GuiStateMachine {
    state: UiState,
}

impl Default for GuiStateMachine {
    fn default() -> Self {
        Self {
            state: UiState::Idle,
        }
    }
}

impl GuiStateMachine {
    fn state(&self) -> &UiState {
        &self.state
    }

    fn is_busy(&self) -> bool {
        matches!(self.state, UiState::Scanning | UiState::Executing { .. })
    }

    fn can_execute(&self) -> bool {
        matches!(
            &self.state,
            UiState::Planned {
                executable_count,
            } if *executable_count > 0
        )
    }

    fn can_cancel(&self) -> bool {
        matches!(self.state, UiState::Executing { .. })
    }

    fn progress_window_visible(&self) -> bool {
        match self.state {
            UiState::Executing { .. } | UiState::Finished { .. } | UiState::Cancelled { .. } => {
                true
            }
            UiState::Failed { scan_failed, .. } => !scan_failed,
            _ => false,
        }
    }

    fn progress_window_title(&self) -> &'static str {
        match self.state {
            UiState::Executing { .. } => strings::GUI_EXECUTING_STATUS,
            UiState::Finished { .. } => strings::GUI_DONE,
            UiState::Cancelled { .. } => strings::GUI_CANCELLED_TITLE,
            UiState::Failed { .. } => strings::GUI_FAILED_STATUS,
            _ => strings::GUI_EXECUTING_STATUS,
        }
    }

    fn progress_window_closable(&self) -> bool {
        !matches!(self.state, UiState::Executing { .. })
    }

    fn executable_count(&self) -> Option<usize> {
        match self.state {
            UiState::Planned { executable_count }
            | UiState::Confirming { executable_count }
            | UiState::Executing {
                executable_count, ..
            } => Some(executable_count),
            _ => None,
        }
    }

    fn handle(&mut self, event: UiEvent) -> bool {
        let next = match (self.state.clone(), event) {
            (
                UiState::Idle
                | UiState::Planned { .. }
                | UiState::Finished { .. }
                | UiState::Cancelled { .. }
                | UiState::Failed { .. },
                UiEvent::ScanStarted,
            ) => UiState::Scanning,
            (UiState::Scanning, UiEvent::PlanReady { executable_count }) => {
                UiState::Planned { executable_count }
            }
            (UiState::Planned { executable_count }, UiEvent::ConfirmRequested) => {
                UiState::Confirming { executable_count }
            }
            (UiState::Confirming { executable_count }, UiEvent::ConfirmDeclined) => {
                UiState::Planned { executable_count }
            }
            (UiState::Confirming { executable_count }, UiEvent::ExecuteStarted) => {
                UiState::Executing {
                    executable_count,
                    completed: 0,
                    total: 0,
                }
            }
            (UiState::Confirming { .. }, UiEvent::ModeSwitched) => UiState::Idle,
            (
                UiState::Executing {
                    executable_count, ..
                },
                UiEvent::Progress {
                    completed, total, ..
                },
            ) => UiState::Executing {
                executable_count,
                completed,
                total,
            },
            (
                UiState::Executing { .. },
                UiEvent::Done {
                    completed,
                    total,
                    failed,
                },
            ) => {
                if failed {
                    UiState::Failed {
                        reason: strings::GUI_RESULT_FAILED.to_string(),
                        scan_failed: false,
                    }
                } else {
                    UiState::Finished { completed, total }
                }
            }
            (UiState::Executing { .. }, UiEvent::Cancelled { completed, total }) => {
                UiState::Cancelled { completed, total }
            }
            (
                UiState::Scanning | UiState::Executing { .. },
                UiEvent::Error {
                    reason,
                    scan_failed,
                },
            ) => UiState::Failed {
                reason,
                scan_failed,
            },
            (
                UiState::Idle
                | UiState::Planned { .. }
                | UiState::Finished { .. }
                | UiState::Cancelled { .. }
                | UiState::Failed { .. },
                UiEvent::ModeSwitched,
            ) => UiState::Idle,
            _ => return false,
        };
        self.state = next;
        true
    }

    fn label(&self) -> &'static str {
        match self.state {
            UiState::Idle => strings::GUI_IDLE_STATUS,
            UiState::Scanning => strings::GUI_SCANNING_STATUS,
            UiState::Planned { .. } => strings::GUI_PLAN_READY_STATUS,
            UiState::Confirming { .. } => strings::GUI_CONFIRM_STATUS,
            UiState::Executing { .. } => strings::GUI_EXECUTING_STATUS,
            UiState::Finished { .. } => strings::GUI_DONE,
            UiState::Cancelled { .. } => strings::GUI_CANCELLED_STATUS,
            UiState::Failed { .. } => strings::GUI_FAILED_STATUS,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct ProgressState {
    completed: usize,
    total: usize,
    current: String,
    logs: VecDeque<String>,
    failures: Vec<String>,
    result: Option<exec::RunResult>,
}

impl ProgressState {
    fn log(&mut self, message: impl Into<String>) {
        self.logs.push_back(message.into());
        while self.logs.len() > 500 {
            self.logs.pop_front();
        }
    }
}

struct ProgressObserver {
    state: Arc<Mutex<ProgressState>>,
    sender: mpsc::Sender<Worker>,
}

impl exec::RunObserver for ProgressObserver {
    fn progress(&mut self, completed: usize, total: usize, current: &Path) {
        let mut state = self.state.lock().unwrap();
        state.completed = completed;
        state.total = total;
        state.current = current.display().to_string();
        let _ = self.sender.send(Worker::Progress {
            completed,
            total,
            current: current.display().to_string(),
        });
    }

    fn log(&mut self, level: exec::RunLogLevel, message: &str) {
        let mut state = self.state.lock().unwrap();
        if level == exec::RunLogLevel::Error {
            state.failures.push(message.to_string());
        }
        state.log(message);
    }
}

#[derive(Clone)]
enum Worker {
    Plan(Arc<plan::BuiltPlan>),
    DtPrep(usize),
    Progress {
        completed: usize,
        total: usize,
        current: String,
    },
    Failed(String),
    Csv(Result<String, String>),
    Finished(exec::RunResult),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ActionCounts {
    archive: usize,
    duplicate: usize,
    conflict: usize,
    skip: usize,
    recycle: usize,
    rename: usize,
    inferred: usize,
}

fn counts_for(built: &plan::BuiltPlan) -> ActionCounts {
    let mut counts = ActionCounts {
        inferred: built.inferred,
        ..ActionCounts::default()
    };
    for action in &built.actions {
        match action.kind {
            plan::ActionKind::Archive => counts.archive += 1,
            plan::ActionKind::Duplicate => counts.duplicate += 1,
            plan::ActionKind::Conflict => counts.conflict += 1,
            plan::ActionKind::Skip => counts.skip += 1,
            plan::ActionKind::Recycle => counts.recycle += 1,
            plan::ActionKind::Rename => counts.rename += 1,
        }
    }
    counts
}

fn grouped_counts(built: &plan::BuiltPlan) -> BTreeMap<String, BTreeMap<String, usize>> {
    let mut output = BTreeMap::new();
    for action in &built.actions {
        if action.kind == plan::ActionKind::Skip {
            continue;
        }
        let relative = action.target.strip_prefix(&action.target).ok();
        let _ = relative;
        let mut components = action.target.components().rev();
        let _file = components.next();
        let city = components
            .next()
            .map(|value| value.as_os_str().to_string_lossy().to_string())
            .unwrap_or_else(|| "-".into());
        let year = components
            .next()
            .map(|value| value.as_os_str().to_string_lossy().to_string())
            .unwrap_or_else(|| "-".into());
        *output
            .entry(year)
            .or_insert_with(BTreeMap::new)
            .entry(city)
            .or_insert(0) += 1;
    }
    output
}

fn action_matches(
    action: &plan::PlanAction,
    filter: Option<plan::ActionKind>,
    search: &str,
) -> bool {
    if filter.is_some_and(|kind| action.kind != kind) {
        return false;
    }
    if search.is_empty() {
        return true;
    }
    let search = search.to_lowercase();
    action
        .source
        .to_string_lossy()
        .to_lowercase()
        .contains(&search)
        || action
            .target
            .to_string_lossy()
            .to_lowercase()
            .contains(&search)
}

fn csv_escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_content(built: &plan::BuiltPlan) -> String {
    let mut output = String::from("\u{feff}");
    output.push_str(&format!(
        "{},{},{},{}\n",
        strings::GUI_ACTION_COLUMN,
        strings::GUI_SOURCE_COLUMN,
        strings::GUI_TARGET_COLUMN,
        strings::GUI_OPTION_COPY
    ));
    for action in &built.actions {
        output.push_str(&format!(
            "{},{},{},{}\n",
            csv_escape(action.kind.label()),
            csv_escape(&action.source.display().to_string()),
            csv_escape(&action.target.display().to_string()),
            csv_escape(if action.copy { "yes" } else { "no" })
        ));
    }
    output
}

fn is_folder(path: &Path) -> bool {
    path.is_dir()
}

fn source_forces_copy(source: &str) -> bool {
    let path = PathBuf::from(source);
    let mut current = Some(path.as_path());
    let mut in_library = false;
    while let Some(path) = current {
        if path
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".photoslibrary"))
        {
            in_library = true;
            break;
        }
        current = path.parent();
    }
    in_library
        || std::fs::metadata(&path)
            .map(|metadata| metadata.permissions().readonly())
            .unwrap_or(false)
}

fn target_nested(source: &str, target: &str) -> bool {
    let source = PathBuf::from(source);
    let target = PathBuf::from(target);
    match (source.canonicalize(), target.canonicalize()) {
        (Ok(source), Ok(target)) => source == target || target.starts_with(source),
        _ => source == target || target.starts_with(&source),
    }
}

fn path_is_target(source: &str, target: &str) -> bool {
    let source = PathBuf::from(source);
    let target = PathBuf::from(target);
    match (source.canonicalize(), target.canonicalize()) {
        (Ok(source), Ok(target)) => source == target,
        _ => source == target,
    }
}

fn run_paths() -> (Option<PathBuf>, Option<PathBuf>) {
    let directory = match config::log_dir() {
        Some(directory) => directory,
        None => std::env::temp_dir().join("photo_sort_city"),
    };
    if fs::create_dir_all(&directory).is_err() {
        let directory = std::env::temp_dir().join("photo_sort_city");
        let _ = fs::create_dir_all(&directory);
        return (None, None);
    }
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let id = std::process::id();
    (
        Some(directory.join(format!("run-{stamp}-{id}.log"))),
        Some(directory.join(format!("run-{stamp}-{id}.json"))),
    )
}

fn sponsor_image(name: &'static str) -> Option<&'static [u8]> {
    match name {
        strings::GUI_SPONSOR_WECHAT => {
            Some(include_bytes!("../../assets/sponsor/wechat.png").as_slice())
        }
        strings::GUI_SPONSOR_ALIPAY => {
            Some(include_bytes!("../../assets/sponsor/alipay.png").as_slice())
        }
        _ => None,
    }
}

fn load_texture_from_bytes(
    context: &egui::Context,
    name: impl Into<String>,
    bytes: &'static [u8],
) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    let pixels = rgba
        .pixels()
        .map(|pixel| egui::Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3]))
        .collect();
    Some(context.load_texture(
        name.into(),
        egui::ColorImage::new([width as usize, height as usize], pixels),
        egui::TextureOptions::LINEAR,
    ))
}

fn load_sponsor_texture(
    context: &egui::Context,
    name: &'static str,
) -> Option<egui::TextureHandle> {
    let bytes = sponsor_image(name)?;
    load_texture_from_bytes(context, format!("sponsor-{name}"), bytes)
}

fn load_logo_texture(context: &egui::Context) -> Option<egui::TextureHandle> {
    load_texture_from_bytes(
        context,
        "logo",
        include_bytes!("../../assets/icons/icon_128x128.png").as_slice(),
    )
}

fn sponsor_texture_names() -> &'static [&'static str] {
    &[strings::GUI_SPONSOR_WECHAT, strings::GUI_SPONSOR_ALIPAY]
}

fn load_sponsor_textures(context: &egui::Context) -> BTreeMap<&'static str, egui::TextureHandle> {
    sponsor_texture_names()
        .iter()
        .filter_map(|&name| load_sponsor_texture(context, name).map(|texture| (name, texture)))
        .collect()
}

pub struct App {
    mode: Mode,
    ui_state: GuiStateMachine,
    source: String,
    target: String,
    options: UiArchiveOptions,
    settings: config::Settings,
    draft_settings: config::Settings,
    show_settings: bool,
    show_about: bool,
    logo_texture: Option<egui::TextureHandle>,
    sponsor_textures: BTreeMap<&'static str, egui::TextureHandle>,
    sponsor_zoom: Option<&'static str>,
    plan: Option<Arc<plan::BuiltPlan>>,
    dt_count: usize,
    progress: Arc<Mutex<ProgressState>>,
    filter: Option<plan::ActionKind>,
    search: String,
    pending_plan: Option<Arc<plan::BuiltPlan>>,
    confirm_answer: Option<bool>,
    progress_window_open: bool,
    message: String,
    font_missing: bool,
    hover_source: bool,
    hover_target: bool,
    cancel: Arc<AtomicBool>,
    receiver: Option<mpsc::Receiver<Worker>>,
    pick_receiver: Option<mpsc::Receiver<(Option<PathBuf>, bool)>>,
    test_receiver:
        Option<mpsc::Receiver<BTreeMap<geocode::ConnectionProvider, geocode::ConnectionStatus>>>,
    test_results: Option<BTreeMap<geocode::ConnectionProvider, geocode::ConnectionStatus>>,
}

impl App {
    pub fn new(context: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&context.egui_ctx);
        let font_missing = !fonts::install(&context.egui_ctx);
        let loaded = config::load_settings();
        let mut settings = loaded.settings;
        config::apply_shell_keys(&mut settings);
        let mode = settings.last_mode.into();
        let sponsor_textures = load_sponsor_textures(&context.egui_ctx);
        let logo_texture = load_logo_texture(&context.egui_ctx);
        Self {
            source: settings.last_source.display().to_string(),
            target: settings.last_target.display().to_string(),
            options: UiArchiveOptions::from(&settings.archive),
            mode,
            ui_state: GuiStateMachine::default(),
            settings: settings.clone(),
            draft_settings: settings,
            show_settings: false,
            show_about: false,
            logo_texture,
            sponsor_textures,
            sponsor_zoom: None,
            plan: None,
            dt_count: 0,
            progress: Arc::new(Mutex::new(ProgressState::default())),
            filter: None,
            search: String::new(),
            pending_plan: None,
            confirm_answer: None,
            progress_window_open: false,
            message: if loaded.config_corrupt {
                strings::CLI_CONFIG_CORRUPT.to_string()
            } else {
                String::new()
            },
            font_missing,
            hover_source: false,
            hover_target: false,
            cancel: Arc::new(AtomicBool::new(false)),
            receiver: None,
            pick_receiver: None,
            test_receiver: None,
            test_results: None,
        }
    }

    fn options(&self) -> plan::ArchiveOptions {
        built_archive_options(&self.options, &self.source)
    }

    fn sync_settings(&mut self) {
        self.settings.last_source = PathBuf::from(&self.source);
        self.settings.last_target = PathBuf::from(&self.target);
        self.settings.last_mode = self.mode.into();
        let archive = &mut self.settings.archive;
        self.options.apply_to(archive);
        match config::save_settings(&self.settings) {
            Ok(()) => {
                if let Some(path) = config::config_path() {
                    self.message = strings::gui_config_saved(&path);
                }
            }
            Err(error) => self.message = error.to_string(),
        }
    }

    fn scan(&mut self) {
        if let Some(message) = scan_input_error(self.mode, &self.source, &self.target) {
            self.message = message.to_string();
            return;
        }
        if !self.ui_state.handle(UiEvent::ScanStarted) {
            return;
        }
        self.plan = None;
        self.dt_count = 0;
        self.cancel = Arc::new(AtomicBool::new(false));
        self.sync_settings();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let source = self.source_for_mode();
        let target = if self.mode == Mode::Archive {
            PathBuf::from(&self.target)
        } else {
            source.clone()
        };
        let options = self.options();
        let settings = self.settings.clone();
        let mode = self.mode;
        thread::spawn(move || {
            let result = match mode {
                Mode::Archive => pipeline::build_archive(&source, &target, &options, &settings)
                    .map(|plan| Worker::Plan(Arc::new(plan))),
                Mode::Dedup => pipeline::build_dedup(&source, &settings)
                    .map(|plan| Worker::Plan(Arc::new(plan))),
                Mode::DtPrep => {
                    dtprep::candidates(&source, &source).map(|files| Worker::DtPrep(files.len()))
                }
            };
            let _ = sender.send(match result {
                Ok(worker) => worker,
                Err(error) => Worker::Failed(error.to_string()),
            });
        });
    }

    fn execute(&mut self, built: Arc<plan::BuiltPlan>) {
        if !self.ui_state.handle(UiEvent::ConfirmRequested) {
            return;
        }
        self.pending_plan = Some(built);
    }

    fn execute_dt_prep(&mut self) {
        if !self.ui_state.handle(UiEvent::ConfirmRequested) {
            return;
        }
        self.pending_plan = None;
    }

    fn execute_dtprep_confirmed(&mut self) {
        if !matches!(self.ui_state.state(), UiState::Executing { .. }) {
            return;
        }
        *self.progress.lock().unwrap() = ProgressState::default();
        self.cancel.store(false, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let state_sender = sender.clone();
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        let root = self.source_for_mode();
        let mode = self.options.dt_mode;
        let converter = dtprep::AdobeDngConverter::new(self.options.converter.clone());
        thread::spawn(move || {
            let mut observer = ProgressObserver {
                state: progress.clone(),
                sender: state_sender,
            };
            let result = match dtprep::prepare(
                &root,
                &root,
                mode,
                &converter,
                Some(&mut observer),
                Some(&cancel),
            ) {
                Ok(prepared) => exec::RunResult {
                    completed: prepared.processed,
                    failed: prepared.failed,
                    cancelled: prepared.cancelled,
                },
                Err(error) => {
                    progress.lock().unwrap().log(error.to_string());
                    exec::RunResult {
                        failed: 1,
                        ..exec::RunResult::default()
                    }
                }
            };
            progress.lock().unwrap().result = Some(result.clone());
            let _ = sender.send(Worker::Finished(result));
        });
    }

    fn execute_confirmed(&mut self, built: Arc<plan::BuiltPlan>) {
        if !matches!(self.ui_state.state(), UiState::Executing { .. }) {
            return;
        }
        let actions: Vec<_> = built
            .actions
            .iter()
            .filter(|action| action.kind != plan::ActionKind::Skip)
            .cloned()
            .collect();
        let executable = Arc::new(plan::BuiltPlan {
            actions,
            skipped: built.skipped,
            inferred: built.inferred,
        });
        *self.progress.lock().unwrap() = ProgressState::default();
        self.cancel.store(false, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let state_sender = sender.clone();
        let first_observer_sender = sender.clone();
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        let mode = self.mode;
        let target = self.source_for_mode();
        let dt_mode = self.options.dt_mode;
        let converter = dtprep::AdobeDngConverter::new(self.options.converter.clone());
        let archive_dt = archive_prep_dt(self.mode, &self.options);
        let (log_path, manifest_path) = run_paths();
        thread::spawn(move || {
            let mut observer = ProgressObserver {
                state: progress.clone(),
                sender: first_observer_sender,
            };
            let result = exec::run_plan(
                &executable,
                exec::RunContext {
                    cancel: Some(&cancel),
                    observer: Some(&mut observer.observer()),
                    log_path,
                    manifest_path,
                },
            );
            let mut result = match result {
                Ok(result) => result,
                Err(error) => {
                    let _ = sender.send(Worker::Failed(error.to_string()));
                    return;
                }
            };
            if archive_dt && !result.cancelled {
                let mut observer = ProgressObserver {
                    state: progress.clone(),
                    sender: state_sender,
                };
                match dtprep::prepare(
                    &target,
                    &target,
                    dt_mode,
                    &converter,
                    Some(&mut observer),
                    Some(&cancel),
                ) {
                    Ok(prepared) => {
                        result.failed += prepared.failed;
                        result.cancelled |= prepared.cancelled;
                    }
                    Err(error) => {
                        let mut state = progress.lock().unwrap();
                        state.log(error.to_string());
                        result.failed += 1;
                    }
                }
            }
            let mut state = progress.lock().unwrap();
            state.result = Some(result.clone());
            for failure in state.failures.clone() {
                let _ = &failure;
            }
            drop(state);
            let _ = sender.send(Worker::Finished(result));
        });
        let _ = mode;
    }

    fn source_for_mode(&self) -> PathBuf {
        if self.mode == Mode::Archive {
            PathBuf::from(&self.source)
        } else {
            PathBuf::from(&self.target)
        }
    }

    fn switch_mode(&mut self, previous: Mode) {
        if !self.ui_state.handle(UiEvent::ModeSwitched) {
            self.mode = previous;
            return;
        }
        self.plan = None;
        self.dt_count = 0;
        self.pending_plan = None;
        self.confirm_answer = None;
        self.receiver = None;
        *self.progress.lock().unwrap() = ProgressState::default();
        self.message.clear();
    }

    fn pick(&mut self, source: bool) {
        let (sender, receiver) = mpsc::channel();
        self.pick_receiver = Some(receiver);
        thread::spawn(move || {
            let path = rfd::FileDialog::new().pick_folder();
            let _ = sender.send((path, source));
        });
    }

    fn test_connections(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.test_receiver = Some(receiver);
        self.test_results = None;
        let settings = self.draft_settings.clone();
        thread::spawn(move || {
            let _ = sender.send(geocode::test_connections(&settings));
        });
    }

    fn export_csv(&mut self, built: Arc<plan::BuiltPlan>) {
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let path = rfd::FileDialog::new()
                .set_file_name("photo-sort-plan.csv")
                .save_file();
            let result = match path {
                Some(path) => fs::write(&path, csv_content(&built))
                    .map(|_| path.display().to_string())
                    .map_err(|error| error.to_string()),
                None => Err(String::new()),
            };
            let _ = sender.send(Worker::Csv(result));
        });
    }

    fn drain_workers(&mut self) {
        if let Some(receiver) = &self.receiver {
            while let Ok(event) = receiver.try_recv() {
                match event {
                    Worker::Plan(value) => {
                        self.plan = Some(value.clone());
                        let executable_count = value
                            .actions
                            .iter()
                            .filter(|action| action.kind != plan::ActionKind::Skip)
                            .count();
                        self.ui_state
                            .handle(UiEvent::PlanReady { executable_count });
                    }
                    Worker::DtPrep(count) => {
                        self.dt_count = count;
                        self.ui_state.handle(UiEvent::PlanReady {
                            executable_count: count,
                        });
                    }
                    Worker::Progress {
                        completed,
                        total,
                        current,
                    } => {
                        self.ui_state.handle(UiEvent::Progress {
                            completed,
                            total,
                            current,
                        });
                    }
                    Worker::Failed(message) => {
                        if message.is_empty() {
                            let state = self.progress.lock().unwrap().clone();
                            let failed = !state.failures.is_empty()
                                || state
                                    .result
                                    .as_ref()
                                    .is_some_and(|result| result.failed > 0);
                            let cancelled =
                                state.result.as_ref().is_some_and(|result| result.cancelled);
                            if cancelled {
                                self.ui_state.handle(UiEvent::Cancelled {
                                    completed: state.completed,
                                    total: state.total,
                                });
                            } else {
                                self.ui_state.handle(UiEvent::Done {
                                    completed: state.completed,
                                    total: state.total,
                                    failed,
                                });
                            }
                            self.progress_window_open = true;
                            self.message = strings::gui_execute_finished(
                                state.completed,
                                state.failures.len(),
                                cancelled,
                            );
                        } else {
                            self.message = message;
                            let scan_failed = matches!(self.ui_state.state(), UiState::Scanning);
                            self.ui_state.handle(UiEvent::Error {
                                reason: strings::GUI_RESULT_FAILED.to_string(),
                                scan_failed,
                            });
                            self.progress_window_open = !scan_failed;
                        }
                    }
                    Worker::Csv(result) => match result {
                        Ok(path) if !path.is_empty() => self.message = path,
                        Err(error) if !error.is_empty() => self.message = error,
                        _ => {}
                    },
                    Worker::Finished(result) => {
                        let failed =
                            result.failed > 0 || !self.progress.lock().unwrap().failures.is_empty();
                        if result.cancelled {
                            self.ui_state.handle(UiEvent::Cancelled {
                                completed: result.completed,
                                total: result.completed + result.failed,
                            });
                        } else {
                            self.ui_state.handle(UiEvent::Done {
                                completed: result.completed,
                                total: result.completed + result.failed,
                                failed,
                            });
                        }
                        self.progress_window_open = true;
                        self.message = strings::gui_execute_finished(
                            result.completed,
                            result.failed,
                            result.cancelled,
                        );
                    }
                }
            }
        }
        if let Some(receiver) = &self.pick_receiver {
            if let Ok((path, source)) = receiver.try_recv() {
                if let Some(path) = path {
                    if source {
                        self.source = path.display().to_string();
                    } else {
                        self.target = path.display().to_string();
                    }
                }
                self.pick_receiver = None;
            }
        }
    }
}

impl App {
    fn handle_confirmation(&mut self) {
        if !matches!(self.ui_state.state(), UiState::Confirming { .. })
            || self.confirm_answer.is_none()
        {
            return;
        }
        let accepted = self.confirm_answer.take().unwrap();
        let pending = self.pending_plan.take();
        if accepted {
            if !self.ui_state.handle(UiEvent::ExecuteStarted) {
                return;
            }
            if let Some(built) = pending {
                self.execute_confirmed(built);
            } else {
                self.execute_dtprep_confirmed();
            }
        } else {
            self.ui_state.handle(UiEvent::ConfirmDeclined);
        }
    }
}

impl From<config::GuiMode> for Mode {
    fn from(value: config::GuiMode) -> Self {
        match value {
            config::GuiMode::Archive => Self::Archive,
            config::GuiMode::Dedup => Self::Dedup,
            config::GuiMode::DtPrep => Self::DtPrep,
        }
    }
}

impl From<Mode> for config::GuiMode {
    fn from(value: Mode) -> Self {
        match value {
            Mode::Archive => Self::Archive,
            Mode::Dedup => Self::Dedup,
            Mode::DtPrep => Self::DtPrep,
        }
    }
}

impl ProgressObserver {
    fn observer(&mut self) -> ProgressObserver {
        ProgressObserver {
            state: self.state.clone(),
            sender: self.sender.clone(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.drain_workers();
        self.handle_confirmation();
        let dropped = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        let hovered = ui.ctx().input(|input| input.raw.hovered_files.len());
        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(texture) = &self.logo_texture {
                    ui.add(
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            texture.id(),
                            egui::vec2(28.0, 32.0),
                        ))
                        .max_size(egui::vec2(28.0, 32.0)),
                    );
                }
                ui.label(
                    egui::RichText::new(strings::APP_NAME)
                        .strong()
                        .color(theme::app_title_text(ui.visuals())),
                );
                if ui.button(strings::GUI_SETTINGS).clicked() {
                    self.draft_settings = self.settings.clone();
                    self.show_about = false;
                    self.show_settings = true;
                }
                if ui.button(strings::GUI_ABOUT).clicked() {
                    self.show_settings = false;
                    self.show_about = true;
                }
                ui.separator();
                ui.label(self.ui_state.label());
                ui.label(&self.message);
            });
            if self.font_missing {
                ui.label(
                    egui::RichText::new(strings::MISSING_CJK_FONT)
                        .color(theme::status_error(ui.ctx())),
                );
            }
        });

        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let amap = if self.options.offline {
                    strings::GUI_GEO_OFFLINE
                } else if self.settings.amap_key.is_empty() {
                    strings::GUI_GEO_NO_KEY
                } else {
                    strings::GUI_GEO_AVAILABLE
                };
                let tianditu = if self.options.offline {
                    strings::GUI_GEO_OFFLINE
                } else if self.settings.tianditu_key.is_empty() {
                    strings::GUI_GEO_NO_KEY
                } else {
                    strings::GUI_GEO_AVAILABLE
                };
                let nominatim = if self.options.offline {
                    strings::GUI_GEO_OFFLINE
                } else {
                    strings::GUI_GEO_AVAILABLE
                };
                ui.label(strings::gui_provider_status(strings::GUI_GEO_AMAP, amap));
                ui.label(strings::gui_provider_status(
                    strings::GUI_GEO_TIANDITU,
                    tianditu,
                ));
                ui.label(strings::gui_provider_status(
                    strings::GUI_GEO_NOMINATIM,
                    nominatim,
                ));
                ui.separator();
                let route =
                    geocode::resolve_route(&self.settings.proxy, geocode::ProviderGroup::Nominatim);
                ui.label(format!(
                    "{}: {}",
                    strings::GUI_PROXY_MODE,
                    geocode::proxy_label(&route)
                ));
                ui.separator();
                ui.label(self.ui_state.label());
                ui.label(&self.message);
            });
        });

        let mut clicked_mode = None;
        egui::CentralPanel::default().show(ui, |ui| {
            let scan = primary_button(ui, strings::SCAN_AND_PLAN).min_size(egui::vec2(190.0, 34.0));
            ui.horizontal(|ui| {
                let ready = scan_inputs_ready(self.mode, &self.source, &self.target);
                let response = ui.add_enabled(!self.ui_state.is_busy() && ready, scan);
                if response.clicked() {
                    self.scan();
                }
                if !ready {
                    response.on_hover_text(strings::GUI_SCAN_DISABLED_HINT);
                }
                ui.add_space(8.0);
                ui.label(self.ui_state.label());
            });

            let hovered = hovered > 0;
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    group_frame(ui, strings::GUI_WORKSPACE_GROUP, |ui| {
                        let mut source_event = DropZoneEvent {
                            rect: egui::Rect::NOTHING,
                            pick: false,
                        };
                        let mut target_event = None;
                        if self.mode == Mode::Archive
                            && directories_side_by_side(ui.available_width())
                        {
                            ui.columns(2, |columns| {
                                source_event = drop_zone(
                                    &mut columns[0],
                                    strings::GUI_SOURCE_DIRECTORY,
                                    &mut self.source,
                                    self.hover_source,
                                    strings::GUI_DROP_SOURCE,
                                );
                                target_event = Some(drop_zone(
                                    &mut columns[1],
                                    strings::GUI_TARGET_DIRECTORY,
                                    &mut self.target,
                                    self.hover_target,
                                    strings::GUI_DROP_TARGET,
                                ));
                            });
                        } else if self.mode == Mode::Archive {
                            source_event = drop_zone(
                                ui,
                                strings::GUI_SOURCE_DIRECTORY,
                                &mut self.source,
                                self.hover_source,
                                strings::GUI_DROP_SOURCE,
                            );
                            target_event = Some(drop_zone(
                                ui,
                                strings::GUI_TARGET_DIRECTORY,
                                &mut self.target,
                                self.hover_target,
                                strings::GUI_DROP_TARGET,
                            ));
                        } else {
                            source_event = drop_zone(
                                ui,
                                strings::GUI_DIRECTORY,
                                &mut self.target,
                                self.hover_source,
                                strings::GUI_DROP_SOURCE,
                            );
                        }
                        if source_event.pick {
                            self.pick(self.mode == Mode::Archive);
                        }
                        if target_event.is_some_and(|event| event.pick) {
                            self.pick(false);
                        }
                        let pointer = ui.input(|i| i.pointer.hover_pos().unwrap_or_default());
                        self.hover_source = hovered && source_event.rect.contains(pointer);
                        self.hover_target = hovered
                            && target_event.is_some_and(|event| event.rect.contains(pointer));

                        for path in &dropped {
                            if !is_folder(path) {
                                continue;
                            }
                            if self.hover_source {
                                self.source = path.display().to_string();
                            } else if self.hover_target {
                                self.target = path.display().to_string();
                            }
                        }
                    });

                    ui.add_space(8.0);
                    group_frame(ui, strings::GUI_PLAN_GROUP, |ui| {
                        if let Some(built) = self.plan.clone() {
                            let counts = counts_for(&built);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(strings::gui_summary_card(
                                    strings::GUI_SUMMARY_ARCHIVE,
                                    counts.archive,
                                ));
                                ui.label(strings::gui_summary_card(
                                    strings::GUI_SUMMARY_DUPLICATE,
                                    counts.duplicate,
                                ));
                                ui.label(strings::gui_summary_card(
                                    strings::GUI_SUMMARY_CONFLICT,
                                    counts.conflict,
                                ));
                                ui.label(strings::gui_summary_card(
                                    strings::GUI_SUMMARY_SKIP,
                                    counts.skip,
                                ));
                                ui.label(strings::gui_summary_card(
                                    strings::GUI_SUMMARY_INFERRED,
                                    counts.inferred,
                                ));
                            });
                            ui.separator();
                            for (year, cities) in grouped_counts(&built) {
                                for (city, count) in cities {
                                    ui.label(strings::gui_group_count(&year, &city, count));
                                }
                            }
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label(strings::GUI_FILTER_ALL);
                                let mut filter = self.filter;
                                egui::ComboBox::from_id_salt("action-filter")
                                    .selected_text(filter.map_or_else(
                                        || strings::GUI_FILTER_ALL,
                                        |kind| kind.label(),
                                    ))
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut filter,
                                            None,
                                            strings::GUI_FILTER_ALL,
                                        );
                                        for kind in [
                                            plan::ActionKind::Archive,
                                            plan::ActionKind::Duplicate,
                                            plan::ActionKind::Conflict,
                                            plan::ActionKind::Skip,
                                            plan::ActionKind::Recycle,
                                            plan::ActionKind::Rename,
                                        ] {
                                            ui.selectable_value(
                                                &mut filter,
                                                Some(kind),
                                                kind.label(),
                                            );
                                        }
                                    });
                                self.filter = filter;
                                ui.label(strings::GUI_SEARCH);
                                ui.text_edit_singleline(&mut self.search);
                                if ui.button(strings::GUI_EXPORT_CSV).clicked() {
                                    let built = built.clone();
                                    self.export_csv(built);
                                }
                            });
                            egui::ScrollArea::vertical()
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    egui::Grid::new("actions").striped(true).show(ui, |ui| {
                                        ui.label(strings::GUI_ACTION_COLUMN);
                                        ui.label(strings::GUI_SOURCE_COLUMN);
                                        ui.label(strings::GUI_TARGET_COLUMN);
                                        ui.end_row();
                                        for action in built.actions.iter().filter(|action| {
                                            action_matches(action, self.filter, &self.search)
                                        }) {
                                            ui.label(action.kind.label());
                                            ui.label(action.source.display().to_string());
                                            ui.label(action.target.display().to_string());
                                            ui.end_row();
                                        }
                                    });
                                });
                        } else if self.dt_count > 0 {
                            ui.label(strings::gui_dt_preview(self.dt_count));
                        } else {
                            ui.label(strings::GUI_PLAN_EMPTY);
                        }
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(strings::GUI_SETTINGS_GROUP)
                            .strong()
                            .color(theme::group_heading_text(ui.visuals())),
                    );
                    ui.add_space(4.0);
                    let (card_clicked, _) = settings_mode_cards(
                        ui,
                        self.mode,
                        &mut self.options,
                        source_forces_copy(&self.source),
                    );
                    if let Some(mode) = card_clicked {
                        clicked_mode = Some(mode);
                    }
                });
            let previous_mode = self.mode;
            if let Some(mode) = requested_mode(clicked_mode, previous_mode) {
                self.mode = mode;
                self.switch_mode(previous_mode);
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                if self.ui_state.can_cancel()
                    && ui.add(primary_button(ui, strings::CANCEL)).clicked()
                {
                    self.cancel.store(true, Ordering::SeqCst);
                }
                if self.ui_state.can_execute() {
                    let count = self.ui_state.executable_count().unwrap_or_default();
                    let label = strings::gui_execute_with_count(strings::EXECUTE, count);
                    if ui.add(primary_button(ui, &label)).clicked() {
                        if let Some(built) = self.plan.clone() {
                            self.execute(built);
                        } else {
                            self.execute_dt_prep();
                        }
                    }
                }
            });
        });

        let state = self.progress.lock().unwrap().clone();
        if self.ui_state.progress_window_visible() {
            ui.ctx().request_repaint();
            let title = self.ui_state.progress_window_title();
            let mut window = egui::Window::new(title);
            let mut window_open = self.progress_window_open;
            if self.ui_state.progress_window_closable() {
                window = window.open(&mut window_open);
            }
            let window_response = window.show(ui.ctx(), |ui| {
                let ratio = if state.total == 0 {
                    0.0
                } else {
                    state.completed as f32 / state.total as f32
                };
                ui.add(egui::ProgressBar::new(ratio).show_percentage());
                ui.label(format!("{}: {}", strings::GUI_CURRENT_FILE, state.current));
                ui.label(strings::gui_progress(state.completed, state.total));
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(ui, |ui| {
                        for line in &state.logs {
                            ui.label(line);
                        }
                    });
                if !state.failures.is_empty() {
                    ui.separator();
                    ui.label(strings::GUI_RESULT_FAILED);
                    for line in &state.failures {
                        ui.label(line);
                    }
                }
                if !self.ui_state.can_cancel() {
                    if ui.button(strings::GUI_OPEN_TARGET).clicked() {
                        let _ = open::that(self.source_for_mode());
                    }
                    if ui.button(strings::GUI_OPEN_LOGS).clicked() {
                        if let Some(directory) = config::log_dir() {
                            let _ = open::that(directory);
                        }
                    }
                }
            });
            if let Some(window_response) = window_response {
                let window_rect = window_response.response.rect;
                let clicked_outside = ui.input(|input| {
                    input.pointer.primary_clicked()
                        && input
                            .pointer
                            .interact_pos()
                            .is_none_or(|position| !window_rect.contains(position))
                });
                if clicked_outside {
                    window_open = false;
                }
            }
            if self.ui_state.progress_window_closable() {
                self.progress_window_open = window_open;
            }
        }

        if let UiState::Confirming { executable_count } = self.ui_state.state() {
            let count = *executable_count;
            let move_mode = !self.options.copy;
            let duplicates = if self.mode == Mode::Archive {
                PathBuf::from(&self.target).join("Duplicates")
            } else {
                self.source_for_mode().join("_deleted_dups")
            };
            egui::Window::new(strings::GUI_CONFIRM_TITLE).show(ui.ctx(), |ui| {
                ui.label(strings::gui_confirm_message(move_mode, count, &duplicates));
                if self.mode != Mode::DtPrep
                    && (path_is_target(&self.source, &self.target)
                        || target_nested(&self.source, &self.target))
                {
                    ui.label(
                        egui::RichText::new(strings::GUI_CONFIRM_NESTED_WARNING)
                            .color(theme::status_warning(ui.ctx())),
                    );
                }
                ui.horizontal(|ui| {
                    if ui.button(strings::GUI_CONFIRM_YES).clicked() {
                        self.confirm_answer = Some(true);
                    }
                    if ui.button(strings::GUI_CONFIRM_NO).clicked() {
                        self.confirm_answer = Some(false);
                    }
                });
            });
        }

        if self.show_settings {
            self.settings_dialog(ui);
        }
        if self.show_about {
            egui::Window::new(strings::GUI_ABOUT)
                .open(&mut self.show_about)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        if let Some(texture) = &self.logo_texture {
                            ui.add(
                                egui::Image::from_texture(egui::load::SizedTexture::new(
                                    texture.id(),
                                    egui::vec2(64.0, 64.0),
                                ))
                                .max_size(egui::vec2(64.0, 64.0)),
                            );
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(strings::APP_NAME)
                                    .heading()
                                    .strong()
                                    .color(theme::app_title_text(ui.visuals())),
                            );
                            ui.label(
                                egui::RichText::new(format!("v{}", crate::cli::app_version()))
                                    .color(theme::secondary_text(ui.visuals())),
                            );
                        });
                    });
                    ui.separator();
                    ui.label(strings::GUI_ABOUT_INTRO);
                    ui.label(strings::GUI_ABOUT_FEATURES);
                    ui.label(strings::GUI_ABOUT_DEVELOPER);
                    ui.label(strings::GUI_LICENSE);
                    ui.separator();
                    ui.label(strings::GUI_SPONSOR_INTRO);
                    for (name, link) in sponsor::SPONSORS {
                        if ui.button(*name).clicked() {
                            let _ = open::that(link);
                        }
                    }
                    ui.columns(2, |columns| {
                        show_sponsor_qr(
                            &mut columns[0],
                            &mut self.sponsor_zoom,
                            strings::GUI_SPONSOR_WECHAT,
                            &self.sponsor_textures,
                        );
                        show_sponsor_qr(
                            &mut columns[1],
                            &mut self.sponsor_zoom,
                            strings::GUI_SPONSOR_ALIPAY,
                            &self.sponsor_textures,
                        );
                    });
                });
        }
        if let Some(name) = self.sponsor_zoom {
            if let Some(texture) = self.sponsor_textures.get(name) {
                let label = sponsor_qr_label(name).unwrap_or(name);
                let mut open = true;
                egui::Window::new(label)
                    .open(&mut open)
                    .default_height(580.0)
                    .max_height(580.0)
                    .show(ui.ctx(), |ui| {
                        let size = sponsor_zoom_size(texture.resolution_vec2());
                        let response = ui
                            .add(
                                egui::Image::from_texture(egui::load::SizedTexture::new(
                                    texture.id(),
                                    size,
                                ))
                                .max_size(size)
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_text(strings::GUI_SPONSOR_QR_ZOOM_HINT);
                        if response.clicked() {
                            self.sponsor_zoom = None;
                        }
                        ui.label(label);
                    });
                if !open {
                    self.sponsor_zoom = None;
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.sync_settings();
    }
}

impl App {
    fn settings_dialog(&mut self, ui: &mut egui::Ui) {
        let mut open = self.show_settings;
        egui::Window::new(strings::GUI_SETTINGS)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                egui::Grid::new("settings").num_columns(2).show(ui, |ui| {
                    ui.label(strings::GUI_AMAP_KEY);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.draft_settings.amap_key)
                            .password(true),
                    );
                    ui.end_row();
                    ui.label(strings::GUI_TIANDITU_KEY);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.draft_settings.tianditu_key)
                            .password(true),
                    );
                    ui.end_row();
                    ui.label(strings::GUI_PROXY_MODE);
                    ui.horizontal(|ui| {
                        let mode = &mut self.draft_settings.proxy.mode;
                        ui.selectable_value(mode, config::ProxyMode::Direct, strings::PROXY_DIRECT);
                        ui.selectable_value(mode, config::ProxyMode::System, strings::PROXY_SYSTEM);
                        ui.selectable_value(mode, config::ProxyMode::Custom, strings::PROXY_CUSTOM);
                    });
                    ui.end_row();
                    ui.label(strings::GUI_PROXY_CUSTOM_URL);
                    ui.text_edit_singleline(&mut self.draft_settings.proxy.custom_url);
                    ui.end_row();
                    ui.label(strings::GUI_DOMESTIC_OVERRIDE);
                    override_selector(ui, &mut self.draft_settings.proxy.domestic);
                    ui.end_row();
                    ui.label(strings::GUI_NOMINATIM_OVERRIDE);
                    override_selector(ui, &mut self.draft_settings.proxy.nominatim);
                    ui.end_row();
                    ui.label(strings::GUI_PROXY_AUTO_FAILOVER);
                    ui.checkbox(&mut self.draft_settings.proxy.auto_failover, "");
                    ui.end_row();
                });
                if ui.button(strings::GUI_TEST_CONNECTION).clicked() {
                    self.test_connections();
                }
                if let Some(receiver) = &self.test_receiver {
                    if let Ok(results) = receiver.try_recv() {
                        self.test_results = Some(results);
                        self.test_receiver = None;
                    } else {
                        ui.label(strings::GUI_TESTING_CONNECTION);
                    }
                }
                if let Some(results) = &self.test_results {
                    for (provider, status) in results {
                        let name = provider_name(*provider);
                        let label = match status {
                            geocode::ConnectionStatus::Ok => strings::GUI_CONNECTION_OK,
                            geocode::ConnectionStatus::MissingKey => {
                                strings::GUI_CONNECTION_MISSING_KEY
                            }
                            geocode::ConnectionStatus::Failed => strings::GUI_CONNECTION_FAILED,
                        };
                        ui.label(strings::gui_test_result(name, label));
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(strings::GUI_SAVE).clicked() {
                        self.show_settings = false;
                        self.settings = self.draft_settings.clone();
                        self.sync_settings();
                    }
                    if ui.button(strings::GUI_CLOSE).clicked() {
                        self.show_settings = false;
                    }
                });
            });
        self.show_settings = open;
    }
}

#[derive(Debug, Clone, Copy)]
struct DropZoneEvent {
    rect: egui::Rect,
    pick: bool,
}

fn drop_zone(
    ui: &mut egui::Ui,
    title: &'static str,
    value: &mut String,
    hovered: bool,
    hint: &'static str,
) -> DropZoneEvent {
    let fill = if hovered {
        ui.visuals().selection.bg_fill.gamma_multiply(0.45)
    } else {
        ui.visuals().faint_bg_color
    };
    let mut pick = false;
    let response = egui::Frame::new()
        .fill(fill)
        .inner_margin(8.0)
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2(ui.available_width(), 58.0));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .color(theme::field_label_text(ui.visuals())),
                    );
                    let mut text = value.to_string();
                    if ui.text_edit_singleline(&mut text).changed() {
                        *value = text;
                    }
                });
                pick |= ui.button(strings::GUI_PICK).clicked();
                if hovered {
                    ui.label(strings::GUI_DROP_ACTIVE);
                } else {
                    ui.label(hint);
                }
            });
        })
        .response;
    DropZoneEvent {
        rect: response.rect,
        pick,
    }
}

fn directories_side_by_side(available_width: f32) -> bool {
    available_width >= DIRECTORY_SIDE_BY_SIDE_MIN_WIDTH
}

fn primary_button<'a>(ui: &egui::Ui, label: &'a str) -> egui::Button<'a> {
    egui::Button::new(
        egui::RichText::new(label)
            .strong()
            .color(theme::primary_button_text()),
    )
    .fill(theme::primary_button_fill(ui.visuals()))
}

fn group_frame<R>(
    ui: &mut egui::Ui,
    title: &'static str,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(theme::frame_stroke(ui.visuals()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(10.0)
        .shadow(egui::Shadow {
            offset: [0, 0],
            blur: 16,
            spread: 0,
            color: theme::frame_glow(ui.visuals()),
        })
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .color(theme::group_heading_text(ui.visuals())),
            );
            ui.add_space(6.0);
            add_contents(ui)
        })
}

fn mode_card_header(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    selected: bool,
    label: &'static str,
    name_offset: f32,
) -> (egui::Response, egui::Rect) {
    let visuals = ui.visuals();
    let fill = theme::mode_card_header_fill(visuals, selected);
    let stroke = theme::mode_card_stroke(visuals, selected);
    let text_color = theme::mode_card_header_text(visuals, selected);
    let corner_radius = if selected {
        egui::CornerRadius {
            nw: 10,
            ne: 10,
            sw: 0,
            se: 0,
        }
    } else {
        egui::CornerRadius::same(10)
    };

    // Allocate the whole header ourselves so its click target stays intact.
    // Text is painted from the same renderer-level galley that sizing uses;
    // it never goes through Button's own truncation path.
    let response = ui.allocate_rect(rect, egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, corner_radius, fill);
    painter.rect_stroke(rect, corner_radius, stroke, egui::StrokeKind::Inside);
    let name = mode_card_header_name_galley(ui, label, text_color);
    let name_pos = egui::pos2(
        rect.left() + name_offset,
        rect.center().y - name.size().y * 0.5,
    );
    let name_rect = egui::Rect::from_min_size(name_pos, name.size());
    painter.galley(name_pos, name, text_color);

    (
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        name_rect,
    )
}

fn mode_card_header_name_width(ui: &egui::Ui, label: &'static str) -> f32 {
    mode_card_header_name_galley(ui, label, egui::Color32::WHITE)
        .size()
        .x
}

fn mode_card_header_name_galley(
    ui: &egui::Ui,
    label: &'static str,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(label.to_string(), font_id, color)
}

fn mode_card_header_size(ui: &egui::Ui, label: &'static str, name_offset: f32) -> egui::Vec2 {
    let name_width = mode_card_header_name_width(ui, label);
    // The right side keeps the 30% bookmark overlap reserve plus a padding
    // gap. A header whose name was pushed right is widened so that reserve
    // keeps the same relationship to the enlarged header.
    let right_padding = ui.spacing().button_padding.x;
    let width =
        (name_offset + name_width + right_padding) / (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
    egui::vec2(width, 34.0)
}

fn mode_card_header_rects(ui: &egui::Ui, selected_mode: Mode) -> (Vec<egui::Rect>, Vec<f32>) {
    let top_left = ui.cursor().left_top();
    let name_padding = ui.spacing().button_padding.x;
    let mut left = top_left.x;
    let mut rects = Vec::with_capacity(mode_cards().len());
    for (_, label) in mode_cards() {
        let size = mode_card_header_size(ui, label, name_padding);
        let rect = egui::Rect::from_min_size(egui::pos2(left, top_left.y), size);
        rects.push(rect);
        left = rect.left() + rect.width() * (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
    }

    let selected_index = mode_cards()
        .iter()
        .position(|(mode, _)| *mode == selected_mode)
        .expect("selected mode card must be rendered");
    let mut name_offsets = vec![name_padding; rects.len()];
    if let Some(neighbor_index) = selected_index
        .checked_add(1)
        .filter(|index| *index < rects.len())
    {
        let selected_rect = rects[selected_index];
        let neighbor_rect = rects[neighbor_index];
        let avoidance = (selected_rect.right() - neighbor_rect.left()).max(0.0) + name_padding;
        let (_, label) = mode_cards()[neighbor_index];
        let size = mode_card_header_size(ui, label, avoidance);
        rects[neighbor_index] = egui::Rect::from_min_size(neighbor_rect.min, size);
        name_offsets[neighbor_index] = avoidance;

        // Keep the rest of the bookmark chain attached to the widened header.
        let mut left = rects[neighbor_index].left()
            + rects[neighbor_index].width() * (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
        for (index, rect) in rects.iter_mut().enumerate().skip(neighbor_index + 1) {
            let (_, label) = mode_cards()[index];
            let size = mode_card_header_size(ui, label, name_padding);
            *rect = egui::Rect::from_min_size(egui::pos2(left, top_left.y), size);
            left = rect.left() + rect.width() * (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
        }
    }

    (rects, name_offsets)
}

fn mode_card_paint_order(selected_mode: Mode) -> Vec<usize> {
    // Unselected headers keep their left-to-right bookmark cascade. Painting
    // the active header last puts its complete outline on top.
    let selected_index = mode_cards()
        .iter()
        .position(|(mode, _)| *mode == selected_mode)
        .expect("selected mode card must be rendered");
    let mut order: Vec<usize> = (0..mode_cards().len())
        .filter(|index| *index != selected_index)
        .collect();
    order.push(selected_index);
    order
}

fn settings_mode_cards(
    ui: &mut egui::Ui,
    selected_mode: Mode,
    options: &mut UiArchiveOptions,
    archive_copy_forced: bool,
) -> (Option<Mode>, Vec<ModeCardLayout>) {
    let mut clicked_mode = None;
    let mut card_layouts = Vec::new();
    let (header_rects, header_name_offsets) = mode_card_header_rects(ui, selected_mode);
    let header_row = header_rects
        .iter()
        .copied()
        .reduce(|all, rect| all.union(rect))
        .expect("three mode cards must be rendered");

    ui.style_mut().spacing.item_spacing.y = 0.0;
    ui.advance_cursor_after_rect(header_row);
    for ((mode, _), rect) in mode_cards().into_iter().zip(header_rects.clone()) {
        card_layouts.push(ModeCardLayout {
            mode,
            rect,
            name_rect: None,
            content_rect: None,
        });
    }
    for index in mode_card_paint_order(selected_mode) {
        let (mode, label) = mode_cards()[index];
        let selected = selected_mode == mode;
        let (response, name_rect) = mode_card_header(
            ui,
            header_rects[index],
            selected,
            label,
            header_name_offsets[index],
        );
        card_layouts[index].name_rect = Some(name_rect);
        if response.clicked() {
            clicked_mode = Some(mode);
        }
    }

    let content_rect = egui::Frame::new()
        .fill(theme::mode_card_fill(ui.visuals()))
        .stroke(theme::mode_card_stroke(ui.visuals(), true))
        .corner_radius(egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: 10,
            se: 10,
        })
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            match selected_mode {
                Mode::Archive => archive_options(ui, options, archive_copy_forced),
                Mode::Dedup => dedup_options(ui, options),
                Mode::DtPrep => dt_prep_options(ui, options),
            }
        })
        .response
        .rect;
    let selected_layout = card_layouts
        .iter_mut()
        .find(|layout| layout.mode == selected_mode)
        .expect("selected mode card must be rendered");
    selected_layout.content_rect = Some(content_rect);
    (clicked_mode, card_layouts)
}

fn archive_options(ui: &mut egui::Ui, options: &mut UiArchiveOptions, forced: bool) {
    ui.columns(2, |columns| {
        columns[0].vertical(|ui| {
            ui.add_enabled(
                !forced,
                egui::Checkbox::new(&mut options.copy, strings::GUI_OPTION_COPY),
            );
            if forced {
                ui.label(
                    egui::RichText::new(strings::GUI_FORCED_COPY)
                        .color(theme::status_warning(ui.ctx())),
                );
            }
        });
        columns[1].vertical(|ui| infer_city_option(ui, options));
    });

    ui.columns(2, |columns| {
        columns[0].checkbox(&mut options.use_mtime, strings::GUI_OPTION_MTIME);
        columns[1].checkbox(&mut options.offline, strings::GUI_OPTION_OFFLINE);
    });
    ui.columns(2, |columns| {
        columns[0].checkbox(&mut options.sidecars, strings::GUI_OPTION_SIDECARS);
        columns[1].checkbox(
            &mut options.dt_prep,
            strings::GUI_OPTION_DTPREP_AFTER_ARCHIVE,
        );
    });

    ui.add_space(4.0);
}

fn infer_city_option(ui: &mut egui::Ui, options: &mut UiArchiveOptions) {
    let mut infer_city = options.infer_city;
    let mut hours = options.infer_hours;
    ui.horizontal(|ui| {
        ui.checkbox(&mut infer_city, strings::GUI_OPTION_INFER_CITY);
        ui.add_enabled(
            infer_city,
            egui::DragValue::new(&mut hours)
                .speed(0.5)
                .range(0.0..=168.0),
        );
        ui.label(strings::GUI_OPTION_INFER_HOURS);
    });
    options.infer_city = infer_city;
    options.infer_hours = hours;
}

fn dedup_options(ui: &mut egui::Ui, options: &mut UiArchiveOptions) {
    infer_city_option(ui, options);
    ui.checkbox(&mut options.offline, strings::GUI_OPTION_OFFLINE);
}

fn dt_prep_options(ui: &mut egui::Ui, options: &mut UiArchiveOptions) {
    ui.columns(2, |columns| {
        columns[0].vertical(|ui| {
            ui.label(strings::GUI_OPTION_DTPREP_MODE);
            let mut replace = options.dt_mode == dtprep::DtPrepMode::Replace;
            ui.selectable_value(&mut replace, true, "replace");
            ui.selectable_value(&mut replace, false, "dt_ready");
            options.dt_mode = if replace {
                dtprep::DtPrepMode::Replace
            } else {
                dtprep::DtPrepMode::DtReady
            };
        });
        columns[1].vertical(|ui| {
            ui.label(strings::GUI_OPTION_CONVERTER);
            let mut converter = options.converter.display().to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut converter).desired_width(ui.available_width()))
                .changed()
            {
                options.converter = PathBuf::from(converter);
            }
        });
    });
}

fn show_sponsor_qr(
    ui: &mut egui::Ui,
    zoom: &mut Option<&'static str>,
    name: &'static str,
    textures: &BTreeMap<&'static str, egui::TextureHandle>,
) {
    let Some(texture) = textures.get(name) else {
        return;
    };
    let label = match name {
        strings::GUI_SPONSOR_WECHAT => strings::GUI_SPONSOR_SHOW_WECHAT,
        strings::GUI_SPONSOR_ALIPAY => strings::GUI_SPONSOR_SHOW_ALIPAY,
        _ => return,
    };
    let thumbnail = egui::Image::from_texture(egui::load::SizedTexture::new(
        texture.id(),
        egui::vec2(18.0, 18.0),
    ))
    .max_size(egui::vec2(18.0, 18.0));
    let response = ui
        .add(egui::Button::image_and_text(thumbnail, label))
        .on_hover_text(strings::GUI_SPONSOR_QR_HINT);
    if response.clicked() {
        *zoom = Some(name);
    }
}

fn sponsor_zoom_size(source: egui::Vec2) -> egui::Vec2 {
    let max_size = egui::vec2(420.0, 520.0);
    if source.x <= 0.0 || source.y <= 0.0 {
        return max_size;
    }
    source * (max_size.x / source.x).min(max_size.y / source.y)
}

fn sponsor_qr_label(name: &'static str) -> Option<&'static str> {
    match name {
        strings::GUI_SPONSOR_WECHAT => Some(strings::GUI_SPONSOR_WECHAT_LABEL),
        strings::GUI_SPONSOR_ALIPAY => Some(strings::GUI_SPONSOR_ALIPAY_LABEL),
        _ => None,
    }
}

fn override_selector(ui: &mut egui::Ui, value: &mut config::ProxyOverride) {
    ui.horizontal(|ui| {
        ui.selectable_value(
            value,
            config::ProxyOverride::Inherit,
            strings::GUI_PROXY_INHERIT,
        );
        ui.selectable_value(
            value,
            config::ProxyOverride::Direct,
            strings::GUI_PROXY_FORCED_DIRECT,
        );
        ui.selectable_value(
            value,
            config::ProxyOverride::Proxy,
            strings::GUI_PROXY_FORCED_PROXY,
        );
    });
}

fn provider_name(provider: geocode::ConnectionProvider) -> &'static str {
    match provider {
        geocode::ConnectionProvider::Amap => strings::GUI_GEO_AMAP,
        geocode::ConnectionProvider::Tianditu => strings::GUI_GEO_TIANDITU,
        geocode::ConnectionProvider::Nominatim => strings::GUI_GEO_NOMINATIM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned_machine(executable_count: usize) -> GuiStateMachine {
        let mut machine = GuiStateMachine::default();
        assert!(machine.handle(UiEvent::ScanStarted));
        assert!(machine.handle(UiEvent::PlanReady { executable_count }));
        machine
    }

    #[test]
    fn selected_mode_card_uses_blue_header_and_highlighted_border() {
        for visuals in [theme::light_visuals(), theme::dark_visuals()] {
            let selected_header_fill = theme::mode_card_header_fill(&visuals, true);
            let unselected_header_fill = theme::mode_card_header_fill(&visuals, false);
            let selected_header_text = theme::mode_card_header_text(&visuals, true);
            let unselected_header_text = theme::mode_card_header_text(&visuals, false);
            let selected_stroke = theme::mode_card_stroke(&visuals, true);
            let unselected_stroke = theme::mode_card_stroke(&visuals, false);

            assert_eq!(selected_header_fill, theme::primary_button_fill(&visuals));
            assert_eq!(unselected_header_fill, visuals.faint_bg_color);
            assert_eq!(selected_header_text, egui::Color32::WHITE);
            assert_eq!(unselected_header_text, theme::group_heading_text(&visuals));
            assert_eq!(selected_stroke.color, theme::primary_button_fill(&visuals));
            assert!(selected_stroke.width > unselected_stroke.width);
            assert_eq!(unselected_stroke, theme::frame_stroke(&visuals));
        }
    }

    #[test]
    fn mode_cards_expand_only_selected_mode_without_collapsed_options() {
        for selected_mode in [Mode::Archive, Mode::Dedup, Mode::DtPrep] {
            let context = egui::Context::default();
            theme::apply(&context);
            let mut options = UiArchiveOptions::default();
            let mut layouts = Vec::new();
            let output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 900.0),
                    )),
                    ..egui::RawInput::default()
                },
                |context| {
                    egui::CentralPanel::default().show(context, |ui| {
                        let (_, rendered_layouts) =
                            settings_mode_cards(ui, selected_mode, &mut options, false);
                        layouts = rendered_layouts;
                    });
                },
            );
            output.drop_without_applying_deltas();

            assert_only_selected_card_is_expanded(selected_mode, &layouts);
        }
    }

    #[test]
    fn mode_card_labels_have_no_expand_or_collapse_indicators() {
        assert!(mode_cards()
            .iter()
            .all(|(_, label)| !label.contains(['\u{25B8}', '\u{25BE}'])));
    }

    #[test]
    fn mode_card_headers_share_one_row_above_full_width_options() {
        let context = egui::Context::default();
        theme::apply(&context);
        let mut options = UiArchiveOptions::default();
        let mut layouts = Vec::new();
        let mut expected_metrics = Vec::new();
        let output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 900.0),
                )),
                ..egui::RawInput::default()
            },
            |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    let (_, rendered_layouts) =
                        settings_mode_cards(ui, Mode::DtPrep, &mut options, false);
                    expected_metrics = rendered_layouts
                        .iter()
                        .zip(mode_cards())
                        .map(|(_, (_, label))| {
                            (
                                mode_card_header_name_width(ui, label),
                                ui.spacing().button_padding.x * 2.0,
                            )
                        })
                        .collect();
                    layouts = rendered_layouts;
                });
            },
        );
        output.drop_without_applying_deltas();

        assert_eq!(layouts.len(), 3);
        for (index, (layout, (mode, _))) in layouts.iter().zip(mode_cards()).enumerate() {
            assert_eq!(layout.mode, mode);
            let (name_width, name_padding) = expected_metrics[index];
            let expected_width =
                (name_width + name_padding) / (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
            assert!((layout.rect.width() - expected_width).abs() < 0.01);
            assert!(layout.rect.width() < 800.0 / 3.0);
        }
        let widths: Vec<_> = layouts.iter().map(|layout| layout.rect.width()).collect();
        assert!(widths[0] < widths[1] && widths[1] < widths[2]);
        assert_ne!(widths[0], widths[1]);
        assert_ne!(widths[1], widths[2]);
        assert_ne!(widths[0], widths[2]);
        for (layout, (name_width, name_padding)) in layouts.iter().zip(expected_metrics) {
            let name_left = layout.rect.left() + name_padding * 0.5;
            assert!(name_left > layout.rect.left());
            assert!(name_left < layout.rect.left() + 16.0);
            let blank_reserve = layout.rect.right() - name_left - name_width;
            let minimum_reserve = layout.rect.width() * MODE_CARD_HEADER_OVERLAP_FRACTION;
            let right_padding = name_padding * 0.5;
            assert!((blank_reserve - minimum_reserve - right_padding).abs() < 0.1);
        }
        for pair in layouts.windows(2) {
            let (left, right) = (&pair[0], &pair[1]);
            assert_eq!(left.rect.top(), right.rect.top());
            assert_eq!(left.rect.height(), right.rect.height());
            let overlap = left.rect.right() - right.rect.left();
            let expected_overlap = left.rect.width() * MODE_CARD_HEADER_OVERLAP_FRACTION;
            assert!(overlap > 0.0);
            assert!((overlap - expected_overlap).abs() < 0.1);
        }
        assert_only_selected_card_is_expanded(Mode::DtPrep, &layouts);
        let header_row = layouts
            .iter()
            .map(|layout| layout.rect)
            .reduce(|all, rect| all.union(rect))
            .expect("three mode cards must be rendered");
        let content = layouts[2].content_rect.expect("selected options");
        assert!(content.top() >= header_row.bottom());
        assert!(content.left() <= header_row.left());
        assert!(content.right() >= header_row.right());
    }

    #[test]
    fn mode_card_name_render_galleys_are_single_line_without_ellipsis() {
        let context = egui::Context::default();
        theme::apply(&context);
        let mut galleys = Vec::new();
        let output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 900.0),
                )),
                ..egui::RawInput::default()
            },
            |context| {
                egui::CentralPanel::default().show(context, |ui| {
                    galleys = mode_cards()
                        .into_iter()
                        .map(|(_, label)| {
                            (
                                label,
                                mode_card_header_name_galley(ui, label, egui::Color32::WHITE),
                            )
                        })
                        .collect();
                });
            },
        );
        output.drop_without_applying_deltas();

        for (label, galley) in galleys {
            assert_eq!(galley.job.text, label);
            assert_eq!(galley.rows.len(), 1);
            assert!(!galley.elided);
        }
    }

    #[test]
    fn mode_cards_paint_unselected_headers_before_the_active_header() {
        for selected_mode in [Mode::Archive, Mode::Dedup, Mode::DtPrep] {
            let selected_index = mode_cards()
                .iter()
                .position(|(mode, _)| *mode == selected_mode)
                .expect("selected mode exists");
            let order = mode_card_paint_order(selected_mode);
            assert_eq!(order.last().copied(), Some(selected_index));
            assert_eq!(order.len(), mode_cards().len());
            assert!(order[..order.len() - 1]
                .iter()
                .all(|index| *index != selected_index));
            assert_eq!(
                order.len(),
                order
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
            );
        }
    }

    #[test]
    fn overlapping_headers_keep_every_mode_name_visible_for_every_selection() {
        for selected_mode in [Mode::Archive, Mode::Dedup, Mode::DtPrep] {
            let context = egui::Context::default();
            theme::apply(&context);
            let mut options = UiArchiveOptions::default();
            let mut layouts = Vec::new();
            let mut metrics = Vec::new();
            let mut button_padding = 0.0;
            let output = context.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 900.0),
                    )),
                    ..egui::RawInput::default()
                },
                |context| {
                    egui::CentralPanel::default().show(context, |ui| {
                        let (_, rendered_layouts) =
                            settings_mode_cards(ui, selected_mode, &mut options, false);
                        metrics = rendered_layouts
                            .iter()
                            .zip(mode_cards())
                            .map(|(_, (_, label))| mode_card_header_name_width(ui, label))
                            .collect();
                        button_padding = ui.spacing().button_padding.x;
                        layouts = rendered_layouts;
                    });
                },
            );
            output.drop_without_applying_deltas();

            let paint_order = mode_card_paint_order(selected_mode);
            for (paint_position, index) in paint_order.iter().enumerate() {
                let layout = &layouts[*index];
                let name_rect = layout
                    .name_rect
                    .expect("mode card header must expose its rendered name");
                for later_index in &paint_order[paint_position + 1..] {
                    let later_rect = layouts[*later_index].rect;
                    let intersects = name_rect.right() > later_rect.left() + 0.1
                        && name_rect.left() < later_rect.right() - 0.1;
                    assert!(
                        !intersects,
                        "{:?} name must stay left of a later header",
                        layout.mode,
                    );
                }
            }

            let selected_index = paint_order
                .last()
                .copied()
                .expect("paint order must contain the active header");
            let selected_rect = layouts[selected_index].rect;
            if let Some(neighbor_index) = selected_index
                .checked_add(1)
                .filter(|index| *index < layouts.len())
            {
                let neighbor = &layouts[neighbor_index];
                let avoidance =
                    (selected_rect.right() - neighbor.rect.left()).max(0.0) + button_padding;
                let name_rect = neighbor
                    .name_rect
                    .expect("mode card header must expose its rendered name");
                assert!((name_rect.left() - (neighbor.rect.left() + avoidance)).abs() < 0.1);
                let expected_width = (avoidance + metrics[neighbor_index] + button_padding)
                    / (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
                assert!((neighbor.rect.width() - expected_width).abs() < 0.1);
                let reserved_start = neighbor.rect.left()
                    + neighbor.rect.width() * (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);
                assert!((reserved_start - (name_rect.right() + button_padding)).abs() < 0.1);
            }

            for pair in layouts.windows(2) {
                let (left, right) = (&pair[0], &pair[1]);
                assert!(left.rect.top() == right.rect.top());
                assert!(left.rect.height() == right.rect.height());
                let overlap = left.rect.right() - right.rect.left();
                let expected_overlap = left.rect.width() * MODE_CARD_HEADER_OVERLAP_FRACTION;
                assert!(overlap > 0.0);
                assert!((overlap - expected_overlap).abs() < 0.1);
            }
            for index in 0..layouts.len() {
                let left_name_right = layouts[index]
                    .name_rect
                    .expect("mode card header must expose its rendered name")
                    .right();
                let reserved_start = layouts[index].rect.left()
                    + layouts[index].rect.width() * (1.0 - MODE_CARD_HEADER_OVERLAP_FRACTION);

                assert!(reserved_start + 0.1 >= left_name_right);
                if index + 1 < layouts.len() {
                    assert!(layouts[index + 1].rect.left() + 0.1 >= reserved_start);
                    assert!(layouts[index + 1].rect.left() + 0.1 >= left_name_right);
                }
            }
        }
    }

    #[test]
    fn archive_options_initialize_from_loaded_settings() {
        let settings = config::ArchiveSettings {
            copy: true,
            infer_city: false,
            infer_hours: 6.0,
            use_mtime: true,
            offline: true,
            sidecars: true,
            dt_prep: true,
            dt_mode: dtprep::DtPrepMode::DtReady,
            converter: PathBuf::from("converter"),
        };
        let options = UiArchiveOptions::from(&settings);
        assert_eq!(
            options,
            UiArchiveOptions {
                copy: true,
                infer_city: false,
                infer_hours: 6.0,
                use_mtime: true,
                offline: true,
                sidecars: true,
                dt_prep: true,
                dt_mode: dtprep::DtPrepMode::DtReady,
                converter: PathBuf::from("converter"),
            }
        );
    }

    #[test]
    fn sponsor_qr_images_are_embedded_pngs() {
        for (name, file_name) in [
            (strings::GUI_SPONSOR_WECHAT, "wechat.png"),
            (strings::GUI_SPONSOR_ALIPAY, "alipay.png"),
        ] {
            let bytes = sponsor_image(name).expect("sponsor image should be embedded");
            assert!(bytes.len() > 8);
            assert_eq!(
                &bytes[..8],
                &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
            );
            let decoded = image::load_from_memory(bytes).expect("embedded PNG should decode");
            assert!(decoded.width() > 0 && decoded.height() > 0);
            assert!(file_name.ends_with(".png"));
        }
    }

    #[test]
    fn sponsor_textures_initialize_for_payment_names() {
        let context = egui::Context::default();
        let textures = load_sponsor_textures(&context);

        assert_eq!(textures.len(), sponsor_texture_names().len());
        assert!(textures.contains_key(strings::GUI_SPONSOR_WECHAT));
        assert!(textures.contains_key(strings::GUI_SPONSOR_ALIPAY));
    }

    #[test]
    fn logo_texture_initializes_from_embedded_icon() {
        let context = egui::Context::default();
        let texture = load_logo_texture(&context);

        let texture = texture.expect("embedded logo should initialize");
        assert!(texture.resolution_vec2().x > 0.0);
        assert!(texture.resolution_vec2().y > 0.0);
    }

    #[test]
    fn invalid_texture_bytes_do_not_initialize() {
        let context = egui::Context::default();

        assert!(load_texture_from_bytes(&context, "invalid", b"not-a-png").is_none());
    }

    #[test]
    fn sponsor_zoom_size_stays_inside_max_view() {
        let portrait = sponsor_zoom_size(egui::vec2(1279.0, 1918.0));
        assert!(portrait.y == 520.0);
        assert!((portrait.x - 347.0).abs() < 0.5);

        let landscape = sponsor_zoom_size(egui::vec2(1918.0, 1279.0));
        assert!(landscape.x == 420.0);
        assert!((landscape.y - 280.0).abs() < 0.5);

        assert_eq!(
            sponsor_zoom_size(egui::vec2(0.0, 0.0)),
            egui::vec2(420.0, 520.0)
        );
    }

    #[test]
    fn sponsor_qr_labels_use_payment_names() {
        assert_eq!(
            sponsor_qr_label(strings::GUI_SPONSOR_WECHAT),
            Some(strings::GUI_SPONSOR_WECHAT_LABEL)
        );
        assert_eq!(
            sponsor_qr_label(strings::GUI_SPONSOR_ALIPAY),
            Some(strings::GUI_SPONSOR_ALIPAY_LABEL)
        );
    }

    #[test]
    fn option_toggles_change_built_and_persisted_options_together() {
        let settings = config::ArchiveSettings {
            copy: false,
            infer_city: true,
            infer_hours: 12.0,
            use_mtime: false,
            offline: false,
            sidecars: false,
            dt_prep: false,
            ..config::ArchiveSettings::default()
        };
        let mut options = UiArchiveOptions::from(&settings);

        options.copy = !options.copy;
        let mut persisted = settings.clone();
        options.apply_to(&mut persisted);
        let built = built_archive_options(&options, "/tmp/source");
        assert!(options.copy && persisted.copy && built.copy);

        options.infer_city = !options.infer_city;
        persisted = settings.clone();
        options.apply_to(&mut persisted);
        let built = built_archive_options(&options, "/tmp/source");
        assert!(!options.infer_city && !persisted.infer_city && !built.infer_city);

        options.use_mtime = !options.use_mtime;
        persisted = settings.clone();
        options.apply_to(&mut persisted);
        let built = built_archive_options(&options, "/tmp/source");
        assert!(options.use_mtime && persisted.use_mtime && built.use_mtime);

        options.sidecars = !options.sidecars;
        persisted = settings.clone();
        options.apply_to(&mut persisted);
        let built = built_archive_options(&options, "/tmp/source");
        assert!(options.sidecars && persisted.sidecars && built.sidecars);

        options.dt_prep = !options.dt_prep;
        persisted = settings.clone();
        options.apply_to(&mut persisted);
        assert!(options.dt_prep && persisted.dt_prep);
        assert!(archive_prep_dt(Mode::Archive, &options));
        assert!(!archive_prep_dt(Mode::DtPrep, &options));
    }

    #[test]
    fn directory_zones_select_layout_by_available_width() {
        assert!(directories_side_by_side(800.0));
        assert!(directories_side_by_side(DIRECTORY_SIDE_BY_SIDE_MIN_WIDTH));
        assert!(!directories_side_by_side(
            DIRECTORY_SIDE_BY_SIDE_MIN_WIDTH - 1.0
        ));
    }

    fn assert_only_selected_card_is_expanded(selected_mode: Mode, layouts: &[ModeCardLayout]) {
        let expanded: Vec<_> = layouts
            .iter()
            .filter(|layout| layout.content_rect.is_some())
            .map(|layout| layout.mode)
            .collect();
        assert_eq!(expanded, [selected_mode]);
        for collapsed in layouts.iter().filter(|layout| layout.mode != selected_mode) {
            assert_eq!(collapsed.content_rect, None);
        }
    }
    fn executing_machine() -> GuiStateMachine {
        let mut machine = planned_machine(3);
        assert!(machine.handle(UiEvent::ConfirmRequested));
        assert!(machine.handle(UiEvent::ExecuteStarted));
        machine
    }

    #[test]
    fn scan_input_validation_keeps_initial_state_idle() {
        assert_eq!(
            scan_input_error(Mode::Archive, "", ""),
            Some(strings::GUI_SOURCE_REQUIRED)
        );
        assert_eq!(
            scan_input_error(Mode::Archive, "/tmp/source", "   "),
            Some(strings::GUI_TARGET_REQUIRED)
        );
        assert_eq!(
            scan_input_error(Mode::Dedup, "/tmp/source", "   "),
            Some(strings::GUI_SOURCE_REQUIRED)
        );
        assert_eq!(
            scan_input_error(Mode::Archive, "/tmp/source", "/tmp/target"),
            None
        );
        assert_eq!(
            scan_input_error(Mode::Dedup, "/tmp/ignored", "/tmp/source"),
            None
        );

        let machine = GuiStateMachine::default();
        if let Some(message) = scan_input_error(Mode::Archive, "", "") {
            assert_eq!(message, strings::GUI_SOURCE_REQUIRED);
        } else {
            panic!("empty archive input must be rejected");
        }
        assert_eq!(machine.state(), &UiState::Idle);
    }

    #[test]
    fn scan_button_is_disabled_until_mode_directories_are_ready() {
        assert!(!scan_inputs_ready(Mode::Archive, "", ""));
        assert!(!scan_inputs_ready(Mode::Archive, "   ", "/tmp/target"));
        assert!(!scan_inputs_ready(Mode::Archive, "/tmp/source", "   "));
        assert!(!scan_inputs_ready(Mode::Dedup, "", "   "));
        assert!(!scan_inputs_ready(Mode::DtPrep, "/tmp/source", "   "));

        assert!(scan_inputs_ready(
            Mode::Archive,
            "/tmp/source",
            "/tmp/target"
        ));
        assert!(scan_inputs_ready(
            Mode::Dedup,
            "/tmp/ignored",
            " /tmp/source "
        ));
        assert!(scan_inputs_ready(
            Mode::DtPrep,
            "/tmp/ignored",
            " /tmp/source "
        ));
    }

    #[test]
    fn mode_card_header_click_expands_only_clicked_card() {
        let context = egui::Context::default();
        theme::apply(&context);
        let mut options = UiArchiveOptions::default();
        let mut clicked_mode = None;
        let mut card_layouts = Vec::new();
        let screen_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 900.0));
        let initial_input = egui::RawInput {
            screen_rect: Some(screen_rect),
            ..egui::RawInput::default()
        };
        let initial_output = context.run_ui(initial_input, |context| {
            egui::CentralPanel::default().show(context, |ui| {
                let (clicked, layouts) =
                    settings_mode_cards(ui, Mode::Archive, &mut options, false);
                clicked_mode = clicked;
                card_layouts = layouts;
            });
        });
        initial_output.drop_without_applying_deltas();

        assert_eq!(clicked_mode, None);
        assert_eq!(
            card_layouts
                .iter()
                .map(|layout| layout.mode)
                .collect::<Vec<_>>(),
            [Mode::Archive, Mode::Dedup, Mode::DtPrep]
        );
        assert_only_selected_card_is_expanded(Mode::Archive, &card_layouts);

        let mut clicked_at =
            |position: egui::Pos2, selected_mode: Mode| -> (Option<Mode>, Vec<ModeCardLayout>) {
                let mut clicked_mode = None;
                let mut layouts = Vec::new();
                let click_input = egui::RawInput {
                    screen_rect: Some(screen_rect),
                    events: vec![
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::default(),
                        },
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                    ..egui::RawInput::default()
                };
                let click_output = context.run_ui(click_input, |context| {
                    egui::CentralPanel::default().show(context, |ui| {
                        let (clicked, rendered_layouts) =
                            settings_mode_cards(ui, selected_mode, &mut options, false);
                        clicked_mode = clicked;
                        layouts = rendered_layouts;
                    });
                });
                click_output.drop_without_applying_deltas();
                (clicked_mode, layouts)
            };

        let archive_header = card_layouts[0].rect;
        let dedup_header = card_layouts[1].rect;
        let dt_prep_left = card_layouts[2].rect.left();
        let first_overlap_position =
            egui::pos2((archive_header.right() + dedup_header.left()) / 2.0, 25.0);
        let second_overlap_position = egui::pos2((dedup_header.right() + dt_prep_left) / 2.0, 25.0);
        let visible_dedup_position = egui::pos2(dedup_header.center().x, 25.0);

        // The active header is painted last, so it owns its complete rect.
        assert_eq!(
            clicked_at(first_overlap_position, Mode::Archive).0,
            Some(Mode::Archive)
        );
        assert_eq!(
            clicked_at(second_overlap_position, Mode::Archive).0,
            Some(Mode::DtPrep)
        );
        for layout in &card_layouts {
            let visible_name_position = egui::pos2(layout.rect.center().x, 25.0);
            assert_eq!(
                clicked_at(visible_name_position, Mode::Archive).0,
                Some(layout.mode),
                "each card's visible name area must hit its own header"
            );
        }
        let (clicked_mode, _) = clicked_at(visible_dedup_position, Mode::Archive);
        assert_eq!(clicked_mode, Some(Mode::Dedup));

        assert_eq!(
            requested_mode(clicked_mode, Mode::Archive),
            Some(Mode::Dedup)
        );
        let switched_mode = requested_mode(clicked_mode, Mode::Archive).unwrap();
        let switched_layouts = {
            let (_, layouts) = clicked_at(visible_dedup_position, switched_mode);
            assert_eq!(layouts.len(), 3);
            layouts
        };

        assert_eq!(
            switched_layouts
                .iter()
                .map(|layout| layout.mode)
                .collect::<Vec<_>>(),
            [Mode::Archive, Mode::Dedup, Mode::DtPrep]
        );
        assert_only_selected_card_is_expanded(Mode::Dedup, &switched_layouts);
        let mut machine = planned_machine(2);
        assert!(machine.handle(UiEvent::ModeSwitched));
        assert_eq!(machine.state(), &UiState::Idle);
        assert_eq!(requested_mode(Some(Mode::Dedup), Mode::Dedup), None);
    }

    #[test]
    fn progress_window_tracks_state_and_phase() {
        let mut machine = GuiStateMachine::default();
        assert!(machine.handle(UiEvent::ScanStarted));
        assert!(machine.handle(UiEvent::Error {
            reason: strings::GUI_FAILED_STATUS.into(),
            scan_failed: true,
        }));
        assert!(!machine.progress_window_visible());
        assert!(machine.progress_window_closable());

        let mut machine = executing_machine();
        assert!(machine.progress_window_visible());
        assert_eq!(
            machine.progress_window_title(),
            strings::GUI_EXECUTING_STATUS
        );
        assert!(!machine.progress_window_closable());

        assert!(machine.handle(UiEvent::Cancelled {
            completed: 1,
            total: 3,
        }));
        assert!(machine.progress_window_visible());
        assert_eq!(
            machine.progress_window_title(),
            strings::GUI_CANCELLED_TITLE
        );
        assert!(machine.progress_window_closable());
    }

    #[test]
    fn plan_readiness_clears_busy_and_controls_execution_visibility() {
        let mut machine = GuiStateMachine::default();
        assert!(!machine.can_execute());
        assert!(!machine.is_busy());

        assert!(machine.handle(UiEvent::ScanStarted));
        assert_eq!(
            machine.state(),
            &UiState::Scanning,
            "scan_started must enter scanning"
        );
        assert!(machine.is_busy());
        assert!(!machine.can_execute());

        assert!(machine.handle(UiEvent::PlanReady {
            executable_count: 3
        }));
        assert_eq!(
            machine.state(),
            &UiState::Planned {
                executable_count: 3
            },
            "plan_ready must leave scanning"
        );
        assert!(!machine.is_busy(), "plan_ready must clear busy");
        assert!(machine.can_execute(), "planned work must show execute");
        assert_eq!(machine.executable_count(), Some(3));

        assert!(machine.handle(UiEvent::ScanStarted));
        assert!(machine.handle(UiEvent::PlanReady {
            executable_count: 0
        }));
        assert!(!machine.is_busy());
        assert!(!machine.can_execute(), "empty plan must hide execute");
    }

    #[test]
    fn confirmation_and_execution_use_guarded_transitions() {
        let mut machine = planned_machine(3);
        assert!(machine.can_execute());
        assert!(machine.handle(UiEvent::ConfirmRequested));
        assert_eq!(
            machine.state(),
            &UiState::Confirming {
                executable_count: 3
            }
        );
        assert!(!machine.can_execute());
        assert!(!machine.can_cancel());

        assert!(machine.handle(UiEvent::ConfirmDeclined));
        assert_eq!(
            machine.state(),
            &UiState::Planned {
                executable_count: 3
            }
        );

        assert!(machine.handle(UiEvent::ConfirmRequested));
        assert!(machine.handle(UiEvent::ExecuteStarted));
        assert_eq!(
            machine.state(),
            &UiState::Executing {
                executable_count: 3,
                completed: 0,
                total: 0
            }
        );
        assert!(machine.can_cancel(), "executing must show cancel");
        assert!(!machine.can_execute(), "executing must hide execute");
        assert!(machine.is_busy());

        assert!(machine.handle(UiEvent::Progress {
            completed: 1,
            total: 3,
            current: "/tmp/a.jpg".into(),
        }));
        assert_eq!(
            machine.state(),
            &UiState::Executing {
                executable_count: 3,
                completed: 1,
                total: 3
            }
        );
        assert!(machine.can_cancel());

        assert!(machine.handle(UiEvent::Cancelled {
            completed: 1,
            total: 3
        }));
        assert_eq!(
            machine.state(),
            &UiState::Cancelled {
                completed: 1,
                total: 3
            }
        );
        assert!(!machine.is_busy());
        assert!(!machine.can_cancel());
    }

    #[test]
    fn completion_and_errors_set_matching_terminal_states() {
        let mut machine = executing_machine();
        assert!(machine.handle(UiEvent::Done {
            completed: 3,
            total: 3,
            failed: false,
        }));
        assert_eq!(
            machine.state(),
            &UiState::Finished {
                completed: 3,
                total: 3
            }
        );
        assert!(!machine.is_busy());
        assert!(!machine.can_cancel());

        let mut machine = executing_machine();
        assert!(machine.handle(UiEvent::Done {
            completed: 2,
            total: 3,
            failed: true,
        }));
        assert!(matches!(machine.state(), UiState::Failed { .. }));

        let mut machine = GuiStateMachine::default();
        assert!(machine.handle(UiEvent::ScanStarted));
        assert!(machine.handle(UiEvent::Error {
            reason: "scan failed".into(),
            scan_failed: true,
        }));
        assert!(matches!(machine.state(), UiState::Failed { .. }));
        assert!(!machine.is_busy());
        assert!(!machine.progress_window_visible());
    }

    #[test]
    fn finished_states_restart_scanning_and_execution_can_fail() {
        for initial in [
            UiState::Idle,
            UiState::Planned {
                executable_count: 2,
            },
            UiState::Finished {
                completed: 2,
                total: 2,
            },
            UiState::Cancelled {
                completed: 1,
                total: 2,
            },
            UiState::Failed {
                reason: "previous".into(),
                scan_failed: true,
            },
        ] {
            let mut machine = GuiStateMachine { state: initial };
            assert!(machine.handle(UiEvent::ScanStarted));
            assert_eq!(machine.state(), &UiState::Scanning);
        }

        let mut machine = executing_machine();
        assert!(machine.handle(UiEvent::Error {
            reason: "execution failed".into(),
            scan_failed: false,
        }));
        assert!(matches!(machine.state(), UiState::Failed { .. }));
        assert!(machine.progress_window_visible());
        assert_eq!(machine.progress_window_title(), strings::GUI_FAILED_STATUS);
        assert!(machine.progress_window_closable());
    }

    #[test]
    fn mode_switch_clears_workflow_but_not_while_running() {
        for initial in [
            UiState::Idle,
            UiState::Planned {
                executable_count: 1,
            },
            UiState::Confirming {
                executable_count: 1,
            },
            UiState::Finished {
                completed: 1,
                total: 1,
            },
            UiState::Cancelled {
                completed: 1,
                total: 1,
            },
            UiState::Failed {
                reason: "failed".into(),
                scan_failed: true,
            },
        ] {
            let mut machine = GuiStateMachine { state: initial };
            assert!(machine.handle(UiEvent::ModeSwitched));
            assert_eq!(machine.state(), &UiState::Idle);
        }

        let mut machine = GuiStateMachine::default();
        assert!(machine.handle(UiEvent::ScanStarted));
        assert!(!machine.handle(UiEvent::ModeSwitched));
        assert_eq!(machine.state(), &UiState::Scanning);

        let mut machine = executing_machine();
        assert!(!machine.handle(UiEvent::ModeSwitched));
        assert!(matches!(machine.state(), UiState::Executing { .. }));
    }

    #[test]
    fn action_filter_and_search_match_source_or_target() {
        let action = plan::PlanAction {
            kind: plan::ActionKind::Archive,
            source: PathBuf::from("/tmp/unicode space/a.jpg"),
            target: PathBuf::from("/tmp/target/2026/a.jpg"),
            copy: true,
            sidecar_sources: Vec::new(),
            skip_reason: None,
        };
        assert!(action_matches(
            &action,
            Some(plan::ActionKind::Archive),
            "unicode"
        ));
        assert!(!action_matches(
            &action,
            Some(plan::ActionKind::Duplicate),
            ""
        ));
        assert!(!action_matches(&action, None, "missing"));
        assert!(action_matches(&action, None, "target"));
    }

    #[test]
    fn csv_export_is_bom_utf8_and_escapes_fields() {
        let built = plan::BuiltPlan {
            actions: vec![plan::PlanAction {
                kind: plan::ActionKind::Conflict,
                source: PathBuf::from("/tmp/a,\"x\".jpg"),
                target: PathBuf::from("/tmp/target/a.jpg"),
                copy: true,
                sidecar_sources: Vec::new(),
                skip_reason: None,
            }],
            skipped: 1,
            inferred: 2,
        };
        let csv = csv_content(&built);
        assert!(csv.starts_with('\u{feff}'));
        assert!(csv.contains("\"/tmp/a,\"\"x\"\".jpg\""));
        assert!(csv.lines().count() == 2);
    }

    #[test]
    fn nested_target_detection_uses_identity_not_strings() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("./source/target");
        fs::create_dir_all(&target).unwrap();
        let source = source.display().to_string();
        let target = target.display().to_string();
        assert!(target_nested(&source, &target));
        assert!(path_is_target(&source, &source));
        assert!(!path_is_target(&source, &target));
    }

    #[test]
    fn counts_and_groups_cover_all_actions() {
        let built = plan::BuiltPlan {
            actions: vec![
                archive(
                    PathBuf::from("/src/a.jpg"),
                    PathBuf::from("/target/2026/2026-01-01_City/a.jpg"),
                ),
                duplicate(
                    PathBuf::from("/src/b.jpg"),
                    PathBuf::from("/target/Duplicates/2026/b.jpg"),
                ),
                skip(PathBuf::from("/src/c.jpg")),
            ],
            skipped: 1,
            inferred: 3,
        };
        let counts = counts_for(&built);
        assert_eq!(counts.archive, 1);
        assert_eq!(counts.duplicate, 1);
        assert_eq!(counts.skip, 1);
        assert_eq!(counts.inferred, 3);
        let groups = grouped_counts(&built);
        assert_eq!(groups["2026"]["2026-01-01_City"], 1);
    }

    fn archive(source: PathBuf, target: PathBuf) -> plan::PlanAction {
        plan::PlanAction {
            kind: plan::ActionKind::Archive,
            source,
            target,
            copy: true,
            sidecar_sources: Vec::new(),
            skip_reason: None,
        }
    }

    fn duplicate(source: PathBuf, target: PathBuf) -> plan::PlanAction {
        plan::PlanAction {
            kind: plan::ActionKind::Duplicate,
            source,
            target,
            copy: true,
            sidecar_sources: Vec::new(),
            skip_reason: None,
        }
    }

    fn skip(source: PathBuf) -> plan::PlanAction {
        plan::PlanAction {
            kind: plan::ActionKind::Skip,
            source: source.clone(),
            target: source,
            copy: false,
            sidecar_sources: Vec::new(),
            skip_reason: Some(plan::SkipReason::NoTime),
        }
    }
}
