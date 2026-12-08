mod app;
mod fonts;
mod theme;

pub fn run() -> i32 {
    let mut viewport = eframe::egui::ViewportBuilder::default().with_inner_size([1100.0, 720.0]);
    if let Some(icon) = application_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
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

fn application_icon() -> Option<eframe::egui::IconData> {
    let image =
        image::load_from_memory(include_bytes!("../../assets/icons/icon_256x256.png")).ok()?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(eframe::egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}
