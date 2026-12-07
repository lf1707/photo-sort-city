use super::{fonts, theme};
use crate::{config, exec, pipeline, plan, sponsor, strings};
use eframe::egui;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Archive,
    Dedup,
    DtPrep,
}

enum Worker {
    Plan(Arc<plan::BuiltPlan>),
    Done(String, usize),
    Failed(String),
}

pub struct App {
    mode: Mode,
    source: String,
    target: String,
    offline: bool,
    use_mtime: bool,
    copy: bool,
    infer_city: bool,
    infer_hours: u64,
    sidecars: bool,
    settings: config::Settings,
    plan: Option<Arc<plan::BuiltPlan>>,
    busy: bool,
    message: String,
    font_missing: bool,
    cancel: Arc<AtomicBool>,
    receiver: Option<mpsc::Receiver<Worker>>,
}

impl App {
    pub fn new(context: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&context.egui_ctx);
        let font_missing = !fonts::install(&context.egui_ctx);
        let loaded = config::load_settings();
        let mut settings = loaded.settings;
        config::apply_shell_keys(&mut settings);
        Self {
            mode: config::GuiMode::default().into(),
            source: settings.last_source.display().to_string(),
            target: settings.last_target.display().to_string(),
            offline: settings.archive.offline,
            use_mtime: settings.archive.use_mtime,
            copy: settings.archive.copy,
            infer_city: settings.archive.infer_city,
            infer_hours: settings.archive.infer_hours,
            sidecars: settings.archive.sidecars,
            settings,
            plan: None,
            busy: false,
            message: if loaded.config_corrupt {
                strings::CLI_CONFIG_CORRUPT.to_string()
            } else {
                String::new()
            },
            font_missing,
            cancel: Arc::new(AtomicBool::new(false)),
            receiver: None,
        }
    }

    fn options(&self) -> plan::ArchiveOptions {
        plan::ArchiveOptions {
            copy: self.copy,
            infer_city: self.infer_city,
            infer_hours: self.infer_hours,
            use_mtime: self.use_mtime,
            offline: self.offline,
            sidecars: self.sidecars,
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("top").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(strings::GUI_SOURCE_DIRECTORY);
                ui.text_edit_singleline(&mut self.source);
                if ui.button(strings::GUI_PICK).clicked() {
                    self.pick(true);
                }
                ui.separator();
                ui.label(strings::GUI_TARGET_DIRECTORY);
                ui.text_edit_singleline(&mut self.target);
                if ui.button(strings::GUI_PICK).clicked() {
                    self.pick(false);
                }
                ui.separator();
                if ui.button(strings::GUI_SETTINGS).clicked() {
                    self.message = strings::GUI_SETTINGS_NEXT_ROUND.into();
                }
                if ui.button(strings::GUI_SPONSOR).clicked() {
                    if let Some((_, link)) = sponsor::SPONSORS.first() {
                        let _ = open::that(link);
                    }
                }
            });
            if self.font_missing {
                ui.label(egui::RichText::new(strings::MISSING_CJK_FONT).color(egui::Color32::RED));
            }
        });

        let proxy_route = crate::geocode::resolve_route(
            &self.settings.proxy,
            crate::geocode::ProviderGroup::Nominatim,
        );
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(if self.offline {
                    strings::GUI_GEOCODING_OFFLINE
                } else {
                    strings::GUI_GEOCODING_ONLINE
                });
                ui.separator();
                ui.label(format!(
                    "{}：{}",
                    strings::GUI_PROXY,
                    crate::geocode::proxy_label(&proxy_route)
                ));
                ui.separator();
                ui.label(&self.message);
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.mode, Mode::Archive, strings::GUI_MODE_ARCHIVE);
                ui.selectable_value(&mut self.mode, Mode::Dedup, strings::GUI_MODE_DEDUP);
                ui.selectable_value(&mut self.mode, Mode::DtPrep, strings::GUI_MODE_DTPREP);
            });
            ui.add_space(8.0);
            if self.mode == Mode::Archive {
                egui::Grid::new("options").show(ui, |ui| {
                    ui.checkbox(&mut self.copy, strings::GUI_OPTION_COPY);
                    ui.checkbox(&mut self.infer_city, strings::GUI_OPTION_INFER_CITY);
                    ui.end_row();
                    ui.checkbox(&mut self.use_mtime, strings::GUI_OPTION_MTIME);
                    ui.checkbox(&mut self.offline, strings::GUI_OPTION_OFFLINE);
                    ui.end_row();
                    ui.checkbox(&mut self.sidecars, strings::GUI_OPTION_SIDECARS);
                    ui.end_row();
                });
            }
            ui.add_space(10.0);
            if ui.add(egui::Button::new(strings::SCAN_AND_PLAN)).clicked() && !self.busy {
                self.scan();
            }
            ui.add_space(10.0);
            if let Some(built) = &self.plan {
                ui.label(strings::gui_plan_summary(
                    built.actions.len(),
                    built.skipped,
                    built.inferred,
                ));
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("actions").striped(true).show(ui, |ui| {
                        for action in built.actions.iter().take(500) {
                            ui.label(action.kind.label());
                            ui.label(action.source.display().to_string());
                            ui.label("→");
                            ui.label(action.target.display().to_string());
                            ui.end_row();
                        }
                    });
                });
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::RIGHT), |ui| {
                if self.busy && ui.button(strings::CANCEL).clicked() {
                    self.cancel.store(true, Ordering::SeqCst);
                }
                if !self.busy && self.mode != Mode::DtPrep {
                    if let Some(built) = self.plan.clone() {
                        if ui
                            .button(strings::gui_execute_with_count(
                                strings::EXECUTE,
                                built.actions.len(),
                            ))
                            .clicked()
                        {
                            self.execute(built);
                        }
                    }
                }
            });
        });

        if let Some(receiver) = &self.receiver {
            while let Ok(event) = receiver.try_recv() {
                match event {
                    Worker::Plan(value) => {
                        self.plan = Some(value);
                        self.busy = false;
                    }
                    Worker::Done(message, failures) => {
                        self.message = message;
                        self.busy = false;
                        if failures > 0 {
                            self.plan = None;
                        }
                    }
                    Worker::Failed(message) => {
                        self.message = message;
                        self.busy = false;
                    }
                }
            }
        }
    }
}

impl App {
    fn scan(&mut self) {
        if self.mode == Mode::DtPrep {
            self.message = strings::GUI_DTPREP_NEXT_ROUND.into();
            self.plan = None;
            return;
        }
        self.busy = true;
        self.cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let source = if self.mode == Mode::Archive {
            PathBuf::from(&self.source)
        } else {
            PathBuf::from(&self.target)
        };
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
                Mode::Archive => pipeline::build_archive(&source, &target, &options, &settings),
                Mode::Dedup => pipeline::build_dedup(&source, &settings),
                Mode::DtPrep => Err(anyhow::anyhow!(strings::GUI_DTPREP_NEXT_ROUND)),
            };
            match result {
                Ok(value) => {
                    let _ = sender.send(Worker::Plan(Arc::new(value)));
                }
                Err(error) => {
                    let _ = sender.send(Worker::Failed(error.to_string()));
                }
            }
        });
    }

    fn execute(&mut self, built: Arc<plan::BuiltPlan>) {
        self.busy = true;
        self.cancel.store(false, Ordering::SeqCst);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let cancel = self.cancel.clone();
        thread::spawn(move || {
            let result = exec::run_plan(
                &built,
                exec::RunContext {
                    cancel: Some(&cancel),
                    observer: None,
                    log_path: None,
                    manifest_path: None,
                },
            )
            .unwrap_or_else(|error| {
                let _ = sender.send(Worker::Failed(error.to_string()));
                exec::RunResult::default()
            });
            let failures = result.failed + usize::from(result.cancelled);
            let message = if failures == 0 {
                strings::GUI_DONE.to_string()
            } else {
                strings::gui_done_with_failures(failures)
            };
            let _ = sender.send(Worker::Done(message, failures));
        });
    }

    fn pick(&mut self, source: bool) {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let path = rfd::FileDialog::new().pick_folder();
            let _ = sender.send(path);
        });
        if let Ok(Some(path)) = receiver.recv() {
            if source {
                self.source = path.display().to_string();
            } else {
                self.target = path.display().to_string();
            }
        }
    }

    #[allow(dead_code)]
    fn source_for_mode(&self) -> PathBuf {
        if self.mode == Mode::Archive {
            PathBuf::from(&self.source)
        } else {
            PathBuf::from(&self.target)
        }
    }
}
