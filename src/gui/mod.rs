mod app;
mod fonts;
mod theme;

pub fn run() -> i32 {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]),
        ..eframe::NativeOptions::default()
    };
    match eframe::run_native(
        crate::strings::APP_NAME,
        options,
        Box::new(|context| Ok(Box::new(app::App::new(context)))),
    ) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{}", crate::strings::gui_start_failed(&error));
            1
        }
    }
}
