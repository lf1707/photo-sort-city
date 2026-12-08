pub fn apply(context: &eframe::egui::Context) {
    context.set_theme(eframe::egui::ThemePreference::Dark);
    let mut visuals = eframe::egui::Visuals::dark();
    visuals.panel_fill = eframe::egui::Color32::from_rgb(17, 23, 36);
    visuals.window_fill = eframe::egui::Color32::from_rgb(22, 29, 44);
    visuals.extreme_bg_color = eframe::egui::Color32::from_rgb(11, 16, 26);
    visuals.faint_bg_color = eframe::egui::Color32::from_rgb(26, 34, 51);
    visuals.selection.bg_fill = eframe::egui::Color32::from_rgb(37, 99, 235);
    visuals.selection.stroke.color = eframe::egui::Color32::WHITE;
    visuals.widgets.hovered.bg_fill = eframe::egui::Color32::from_rgb(31, 47, 78);
    visuals.widgets.active.bg_fill = eframe::egui::Color32::from_rgb(37, 99, 235);
    visuals.widgets.active.fg_stroke.color = eframe::egui::Color32::WHITE;
    context.set_visuals(visuals);
}
