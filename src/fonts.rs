//! Шрифты: системные шрифты Windows как запасные для символов, которых нет во
//! встроенных шрифтах egui, и выбор шрифта редактора.
//!
//! Файлы берутся из `%WINDIR%\Fonts` (есть на любой Windows 10/11, в exe не вшиваются).
//! Отсутствующий файл молча пропускается — остаются встроенные шрифты egui.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// Семейство шрифта редактора.
const EDITOR_FAMILY: &str = "editor";

/// Семейство жирного шрифта заголовков превью (его ищет патч `egui_commonmark`).
const HEADING_FAMILY: &str = "heading";

/// Жирное начертание того же Ubuntu, что у основного текста egui (Ubuntu Light);
/// вшито в exe — в Windows его нет. Лицензия — `licenses/ubuntu-font/`.
const HEADING_FONT: &[u8] = include_bytes!("../assets/fonts/Ubuntu-Bold.ttf");

/// Запасные шрифты для символов, эмодзи и письменностей вне встроенного набора.
const FALLBACK_FILES: &[(&str, &str)] = &[
    ("Segoe UI Symbol", "seguisym.ttf"),
    ("Segoe UI Emoji", "seguiemj.ttf"),
    // В Symbol и Emoji нет ряда знаков валют, включая ₽ и ₿.
    ("Segoe UI", "segoeui.ttf"),
    ("Malgun Gothic", "malgun.ttf"),
    ("Nirmala UI", "Nirmala.ttc"),
    ("Leelawadee UI", "leelawui.ttf"),
];

/// Моноширинные шрифты, которые можно выбрать для редактора (название, файл).
const EDITOR_FONT_FILES: &[(&str, &str)] = &[
    ("Consolas", "consola.ttf"),
    ("Cascadia Mono", "CascadiaMono.ttf"),
    ("Cascadia Code", "CascadiaCode.ttf"),
    ("Lucida Console", "lucon.ttf"),
    ("Courier New", "cour.ttf"),
];

/// Название встроенного моноширинного шрифта egui.
pub const BUILTIN_EDITOR_FONT: &str = "Hack";

pub fn editor_family() -> FontFamily {
    FontFamily::Name(EDITOR_FAMILY.into())
}

fn fonts_dir() -> Option<PathBuf> {
    std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(|dir| PathBuf::from(dir).join("Fonts"))
}

/// Шрифты редактора, файлы которых есть в системе.
pub fn available_editor_fonts() -> Vec<&'static str> {
    let Some(dir) = fonts_dir() else {
        return Vec::new();
    };
    EDITOR_FONT_FILES
        .iter()
        .filter(|(_, file)| dir.join(file).is_file())
        .map(|(name, _)| *name)
        .collect()
}

fn load(name: &str, file: &str) -> Option<(String, Arc<FontData>)> {
    let path = fonts_dir()?.join(file);
    match std::fs::read(&path) {
        Ok(bytes) => Some((name.to_owned(), Arc::new(FontData::from_owned(bytes)))),
        Err(e) => {
            log::info!("font {name} not available ({}): {e}", path.display());
            None
        }
    }
}

/// Устанавливает шрифты в контекст. `editor_font` — название из
/// [`available_editor_fonts`]; `None` или недоступный — встроенный моноширинный.
/// Вызывать при старте и при смене шрифта редактора.
pub fn install(ctx: &egui::Context, editor_font: Option<&str>) {
    let mut defs = FontDefinitions::default();

    // egui выбирает шрифт по первому символу графемы. Встроенный Noto Emoji
    // уже содержит этот символ, но не все лигатуры для последовательностей с ZWJ.
    defs.font_data.insert(
        "NotoEmoji-Regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/NotoEmoji.ttf"
        ))),
    );

    // После встроенных шрифтов, до Segoe UI. При одинаковом кегле
    // ширина ячейки Hack равна 1233/2048 em, Consolas - 1126/2048 em.
    // Отдельное имя сохраняет обычный размер при выборе Consolas в редакторе.
    if let Some((name, mut data)) = load("Consolas for Hack", "consola.ttf") {
        Arc::make_mut(&mut data).tweak.scale = 1233.0 / 1126.0;
        defs.font_data.insert(name.clone(), data);
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(name);
    }

    let fallbacks: Vec<String> = FALLBACK_FILES
        .iter()
        .filter_map(|(name, file)| load(name, file))
        .map(|(name, data)| {
            defs.font_data.insert(name.clone(), data);
            name
        })
        .collect();
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families
            .entry(family)
            .or_default()
            .extend(fallbacks.iter().cloned());
    }

    // Редактор: выбранный шрифт, затем встроенный моноширинный (в нём есть кириллица)
    // и запасные.
    let mut editor = Vec::new();
    if let Some((name, data)) = editor_font
        .and_then(|font| EDITOR_FONT_FILES.iter().find(|(n, _)| *n == font))
        .and_then(|(name, file)| load(name, file))
    {
        defs.font_data.insert(name.clone(), data);
        editor.push(name);
    }
    editor.extend(defs.families[&FontFamily::Monospace].iter().cloned());
    defs.families.insert(editor_family(), editor);

    // Заголовки: Ubuntu Bold, недостающие символы — из обычных пропорциональных.
    defs.font_data.insert(
        HEADING_FAMILY.to_owned(),
        Arc::new(FontData::from_static(HEADING_FONT)),
    );
    let mut heading = vec![HEADING_FAMILY.to_owned()];
    heading.extend(defs.families[&FontFamily::Proportional].iter().cloned());
    defs.families
        .insert(FontFamily::Name(HEADING_FAMILY.into()), heading);

    ctx.set_fonts(defs);
}

#[cfg(all(test, windows))]
#[test]
fn currency_symbols_in_editor_and_preview() {
    let ctx = egui::Context::default();
    install(&ctx, None);
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();

    // В egui 0.36 has_glyph даёт ложный отказ для символов из того же
    // шрифта, что и знак замены. Сравниваем позиции в атласе после раскладки.
    for family in [
        editor_family(),
        FontFamily::Monospace,
        FontFamily::Proportional,
        FontFamily::Name(HEADING_FAMILY.into()),
    ] {
        let font = egui::FontId::new(16.0, family);
        ctx.fonts_mut(|fonts| {
            let mut glyph = |c: char| {
                fonts
                    .layout_no_wrap(c.to_string(), font.clone(), egui::Color32::WHITE)
                    .rows[0]
                    .glyphs[0]
            };
            let replacement = glyph('\u{10ffff}').uv_rect.min;
            let cell = glyph('A').advance_width;
            let mut seen = std::collections::HashSet::new();
            for c in "₽$€£¥₿₴฿₩₸₺₾¢¤".chars() {
                let g = glyph(c);
                assert_ne!(g.uv_rect.min, replacement, "missing {c} in {font:?}");
                assert!(
                    seen.insert(g.uv_rect.min),
                    "duplicate glyph for {c} in {font:?}"
                );
                if font.family == editor_family() || font.family == FontFamily::Monospace {
                    assert!(
                        (g.advance_width - cell).abs() < 0.001,
                        "{c} in {font:?}: {} vs {cell}",
                        g.advance_width
                    );
                }
            }
        });
    }
}

#[cfg(all(test, windows))]
#[test]
fn installed_script_fonts_cover_editor_and_preview() {
    let ctx = egui::Context::default();
    install(&ctx, None);
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    for (file, sample) in [
        ("malgun.ttf", "中文日本語かなカナ한국어"),
        ("Nirmala.ttc", "हिन्दी"),
        ("leelawui.ttf", "ไทย"),
    ] {
        if !fonts_dir().unwrap().join(file).is_file() {
            continue;
        }
        for family in [editor_family(), FontFamily::Proportional] {
            let font = egui::FontId::new(16.0, family);
            ctx.fonts_mut(|fonts| {
                let mut layout = |s: &str| {
                    fonts.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE)
                };
                let replacement = layout("\u{10ffff}").rows[0].glyphs[0].uv_rect.min;
                let line = layout(sample);
                assert!(!line.rows[0].glyphs.is_empty());
                assert!(
                    line.rows[0]
                        .glyphs
                        .iter()
                        .all(|g| g.uv_rect.min != replacement),
                    "{sample} in {font:?}"
                );
            });
        }
    }
}

#[test]
fn emoji_sequences_in_editor_and_preview() {
    let ctx = egui::Context::default();
    install(&ctx, None);
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    for family in [
        editor_family(),
        FontFamily::Proportional,
        FontFamily::Monospace,
        FontFamily::Name(HEADING_FAMILY.into()),
    ] {
        let font = egui::FontId::new(16.0, family);
        ctx.fonts_mut(|fonts| {
            let mut layout =
                |s: &str| fonts.layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::WHITE);
            let replacement = layout("\u{10ffff}").rows[0].glyphs[0].uv_rect.min;
            for s in [
                "👨‍👩‍👧‍👦",
                "🏳️‍🌈",
                "👩‍💻",
                "👩🏽‍💻",
                "🧑‍💻",
                "👨‍🚀",
                "🐻‍❄️",
                "🏴‍☠️",
                "🇷🇺",
                "🇺🇸",
                "👍🏽",
            ] {
                let line = layout(s);
                let glyphs = &line.rows[0].glyphs;
                // egui сохраняет позиции курсора нулевыми продолжениями лигатуры.
                assert_eq!(glyphs.len(), s.chars().count(), "{s} in {font:?}");
                assert_eq!(
                    glyphs.iter().filter(|g| g.advance_width > 0.0).count(),
                    1,
                    "{s} in {font:?}"
                );
                let pos = glyphs[0].uv_rect.min;
                assert_ne!(pos, replacement, "{s} in {font:?}");
                if s.contains('\u{200d}') {
                    let base = layout(&s.chars().next().unwrap().to_string());
                    assert_ne!(pos, base.rows[0].glyphs[0].uv_rect.min, "{s} in {font:?}");
                }
            }
        });
    }
}
