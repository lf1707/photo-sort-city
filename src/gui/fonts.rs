pub fn install(context: &eframe::egui::Context) -> bool {
    let candidates = font_candidates();
    for path in candidates {
        if let Ok(data) = std::fs::read(path) {
            let mut fonts = eframe::egui::FontDefinitions::default();
            fonts.font_data.insert(
                "cjk".into(),
                eframe::egui::FontData::from_owned(data).into(),
            );
            for family in [
                eframe::egui::FontFamily::Proportional,
                eframe::egui::FontFamily::Monospace,
            ] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, "cjk".into());
            }
            context.set_fonts(fonts);
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn font_candidates() -> Vec<std::path::PathBuf> {
    let mut candidates = vec![
        std::path::PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        std::path::PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
        std::path::PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"),
    ];
    if let Ok(entries) = std::fs::read_dir("/System/Library/AssetsV2/com_apple_MobileAsset_Font8") {
        for entry in entries.flatten() {
            candidates.push(entry.path().join("AssetData/PingFang.ttc"));
        }
    }
    candidates
}
#[cfg(target_os = "windows")]
fn font_candidates() -> Vec<&'static str> {
    vec![
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
    ]
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn font_candidates() -> Vec<&'static str> {
    vec![
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ]
}
