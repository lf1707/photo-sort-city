use eframe::egui::{Theme, ThemePreference, Visuals};

pub fn apply(context: &eframe::egui::Context) {
    context.set_theme(ThemePreference::System);
    context.set_visuals_of(Theme::Dark, dark_visuals());
    context.set_visuals_of(Theme::Light, light_visuals());
}

pub fn dark_visuals() -> Visuals {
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
    visuals
}

pub fn light_visuals() -> Visuals {
    let mut visuals = eframe::egui::Visuals::light();
    visuals.panel_fill = eframe::egui::Color32::from_rgb(249, 250, 251);
    visuals.window_fill = eframe::egui::Color32::from_rgb(255, 255, 255);
    visuals.extreme_bg_color = eframe::egui::Color32::from_rgb(255, 255, 255);
    visuals.faint_bg_color = eframe::egui::Color32::from_rgb(239, 246, 255);
    visuals.selection.bg_fill = eframe::egui::Color32::from_rgb(37, 99, 235);
    visuals.selection.stroke.color = eframe::egui::Color32::from_rgb(255, 255, 255);
    visuals.widgets.hovered.bg_fill = eframe::egui::Color32::from_rgb(219, 234, 254);
    visuals.widgets.active.bg_fill = eframe::egui::Color32::from_rgb(37, 99, 235);
    visuals.widgets.active.fg_stroke.color = eframe::egui::Color32::from_rgb(255, 255, 255);
    visuals.widgets.inactive.bg_fill = eframe::egui::Color32::from_rgb(248, 250, 252);
    visuals.widgets.inactive.fg_stroke.color = eframe::egui::Color32::from_rgb(30, 41, 59);
    visuals.widgets.noninteractive.fg_stroke.color = eframe::egui::Color32::from_rgb(30, 41, 59);
    visuals
}

pub fn primary_button_text() -> eframe::egui::Color32 {
    eframe::egui::Color32::WHITE
}

pub fn mode_card_header_text(
    visuals: &eframe::egui::Visuals,
    selected: bool,
) -> eframe::egui::Color32 {
    if selected {
        primary_button_text()
    } else {
        group_heading_text(visuals)
    }
}

pub fn mode_card_fill(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    visuals.window_fill
}

pub fn mode_card_header_fill(
    visuals: &eframe::egui::Visuals,
    selected: bool,
) -> eframe::egui::Color32 {
    if selected {
        primary_button_fill(visuals)
    } else {
        visuals.faint_bg_color
    }
}

pub fn mode_card_stroke(visuals: &eframe::egui::Visuals, selected: bool) -> eframe::egui::Stroke {
    if selected {
        eframe::egui::Stroke::new(2.0, primary_button_fill(visuals))
    } else {
        frame_stroke(visuals)
    }
}

pub fn field_label_text(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    if visuals.dark_mode {
        visuals.strong_text_color()
    } else {
        eframe::egui::Color32::from_rgb(51, 65, 85)
    }
}

pub fn group_heading_text(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    field_label_text(visuals)
}

pub fn app_title_text(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    if visuals.dark_mode {
        visuals.strong_text_color()
    } else {
        eframe::egui::Color32::from_rgb(15, 23, 42)
    }
}

pub fn secondary_text(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    visuals.text_color()
}

pub fn primary_button_fill(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    visuals.widgets.active.bg_fill
}

pub fn frame_border(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    visuals.widgets.active.bg_fill
}

pub fn frame_stroke(visuals: &eframe::egui::Visuals) -> eframe::egui::Stroke {
    eframe::egui::Stroke::new(1.6, frame_border(visuals))
}

pub fn frame_glow(visuals: &eframe::egui::Visuals) -> eframe::egui::Color32 {
    visuals.selection.bg_fill.gamma_multiply(0.12)
}

pub fn status_warning(context: &eframe::egui::Context) -> eframe::egui::Color32 {
    if context.theme() == eframe::egui::Theme::Dark {
        eframe::egui::Color32::YELLOW
    } else {
        eframe::egui::Color32::from_rgb(180, 83, 9)
    }
}

pub fn status_error(context: &eframe::egui::Context) -> eframe::egui::Color32 {
    if context.theme() == eframe::egui::Theme::Dark {
        eframe::egui::Color32::from_rgb(248, 113, 113)
    } else {
        eframe::egui::Color32::from_rgb(185, 28, 28)
    }
}

#[cfg(test)]
fn perceived_brightness(color: eframe::egui::Color32) -> f32 {
    0.2126 * f32::from(color.r()) + 0.7152 * f32::from(color.g()) + 0.0722 * f32::from(color.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_frame_border_is_theme_contrast() {
        let dark = dark_visuals();
        let light = light_visuals();

        assert_eq!(
            frame_border(&light),
            light.widgets.active.bg_fill,
            "light borders derive from the active theme color"
        );
        assert_eq!(
            frame_border(&dark),
            dark.widgets.active.bg_fill,
            "dark borders derive from the active theme color"
        );
        assert!(
            perceived_brightness(frame_border(&light)) < perceived_brightness(light.faint_bg_color),
            "light-theme group borders must read as dark lines"
        );
        assert!(
            perceived_brightness(frame_border(&dark)) > perceived_brightness(dark.faint_bg_color),
            "dark-theme group borders must read as bright lines"
        );
        assert!(frame_stroke(&light).width >= 1.5);
        assert!(frame_stroke(&dark).width >= 1.5);
    }

    #[test]
    fn light_backgrounds_are_brighter_than_dark_backgrounds() {
        let dark = dark_visuals();
        let light = light_visuals();
        let dark_brightness = [
            dark.panel_fill,
            dark.window_fill,
            dark.extreme_bg_color,
            dark.faint_bg_color,
        ]
        .map(perceived_brightness);
        let light_brightness = [
            light.panel_fill,
            light.window_fill,
            light.extreme_bg_color,
            light.faint_bg_color,
        ]
        .map(perceived_brightness);

        assert_ne!(dark.panel_fill, light.panel_fill);
        assert_ne!(dark.window_fill, light.window_fill);
        assert_ne!(dark.extreme_bg_color, light.extreme_bg_color);
        assert_ne!(dark.faint_bg_color, light.faint_bg_color);
        for (dark_value, light_value) in dark_brightness.into_iter().zip(light_brightness) {
            assert!(light_value > dark_value);
        }
    }

    #[test]
    fn light_mode_text_colors_are_explicitly_readable() {
        let dark = dark_visuals();
        let light = light_visuals();

        assert_eq!(primary_button_text(), eframe::egui::Color32::WHITE);
        assert_eq!(
            mode_card_header_text(&light, false),
            eframe::egui::Color32::from_rgb(51, 65, 85)
        );
        assert_eq!(
            mode_card_header_text(&light, true),
            eframe::egui::Color32::WHITE
        );
        assert_eq!(
            group_heading_text(&light),
            eframe::egui::Color32::from_rgb(51, 65, 85)
        );
        assert_eq!(
            app_title_text(&light),
            eframe::egui::Color32::from_rgb(15, 23, 42)
        );
        assert_eq!(
            secondary_text(&light),
            eframe::egui::Color32::from_rgb(30, 41, 59)
        );
        assert_eq!(
            field_label_text(&light),
            group_heading_text(&light),
            "field labels and group headings must use the same readable theme text color"
        );
        assert_eq!(
            primary_button_fill(&light),
            eframe::egui::Color32::from_rgb(37, 99, 235)
        );

        assert_eq!(
            mode_card_header_text(&dark, false),
            dark.strong_text_color()
        );
        assert_eq!(
            mode_card_header_text(&dark, true),
            eframe::egui::Color32::WHITE
        );
        assert_eq!(group_heading_text(&dark), dark.strong_text_color());
        assert_eq!(field_label_text(&dark), dark.strong_text_color());
        assert_eq!(app_title_text(&dark), dark.strong_text_color());
        assert_eq!(secondary_text(&dark), dark.text_color());
        assert_eq!(primary_button_fill(&dark), dark.widgets.active.bg_fill);
    }

    #[test]
    fn status_text_colors_match_theme() {
        let context = eframe::egui::Context::default();
        context.set_theme(ThemePreference::Light);
        assert_eq!(
            status_warning(&context),
            eframe::egui::Color32::from_rgb(180, 83, 9)
        );
        assert_eq!(
            status_error(&context),
            eframe::egui::Color32::from_rgb(185, 28, 28)
        );

        context.set_theme(ThemePreference::Dark);
        assert_eq!(
            status_warning(&context),
            eframe::egui::Color32::from_rgb(255, 255, 0)
        );
        assert_eq!(
            status_error(&context),
            eframe::egui::Color32::from_rgb(248, 113, 113)
        );
    }
}
