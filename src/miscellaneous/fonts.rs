//! The two typefaces Clew is set in, embedded so it reads the same on every
//! system: Inter for the interface, JetBrains Mono for code. Both are under
//! the SIL Open Font License (`assets/licenses/FONTS.md`).

use std::borrow::Cow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::Font;

/// The interface's typeface.
pub const UI: Font = Font::with_name("Inter");
/// The code's typeface.
pub const CODE: Font = Font::with_name("JetBrains Mono");

/// The interface's typeface, medium: the design's weight for what is set
/// a little apart — tabs, tools, headings over a group, keys, chips, the
/// item that is current.
pub const UI_MEDIUM: Font = Font {
    weight: iced::font::Weight::Medium,
    ..UI
};
/// The interface's typeface, semibold: titles and the names that lead a row.
pub const UI_SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..UI
};
/// The code face, semibold: a function where it is defined, a note's name.
pub const CODE_SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..CODE
};
/// The code face, bold: a symbol's name heading what is said about it.
pub const CODE_BOLD: Font = Font {
    weight: iced::font::Weight::Bold,
    ..CODE
};

/// `font` as a browser sets it in a control — a button, an input: in the
/// face's own spacing, where the design's tracking does not reach. Asked
/// for by a stretch the faces do not come in, which the vendored shaper
/// reads as that (`vendor/README.md`).
pub const fn in_control(font: Font) -> Font {
    Font {
        stretch: iced::font::Stretch::SemiExpanded,
        ..font
    }
}

/// `font` tracked as the design's titles are (`letter-spacing: -0.01em`),
/// by a stretch the vendored shaper reads as that ([`in_control`]).
pub const fn titled(font: Font) -> Font {
    Font {
        stretch: iced::font::Stretch::SemiCondensed,
        ..font
    }
}

/// JetBrains Mono Bold's place in [`ALL`]: the face a file icon's letters
/// are cut from.
pub const CODE_BOLD_FACE: usize = 5;

/// Inter SemiBold's place in [`ALL`], the heaviest of the interface's
/// faces: what a drawn mark's letter is cut from (Rattle's R).
pub const UI_BOLD_FACE: usize = 2;

/// Every embedded face: Inter regular, medium and semibold; JetBrains Mono
/// regular, semibold, bold and italic.
pub const ALL: [&[u8]; 7] = [
    include_bytes!("../../assets/fonts/Inter-Regular.otf"),
    include_bytes!("../../assets/fonts/Inter-Medium.otf"),
    include_bytes!("../../assets/fonts/Inter-SemiBold.otf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Italic.ttf"),
];

/// Load the embedded faces into the renderer's font system, for a renderer
/// built without the app's builder (the tests' headless one). Idempotent.
#[cfg(test)]
pub fn load() {
    let mut system = iced::advanced::graphics::text::font_system()
        .write()
        .expect("the font system");
    for face in ALL {
        system.load_font(Cow::Borrowed(face));
    }
}

/// Draw Chinese in the forms of the script `lang` is written in: a character
/// both scripts share is not drawn alike in the two, and the system's language,
/// which the shaper reads, may be another than the one Clew is shown in. Other
/// languages are left to the system's, as they were.
pub fn follow(lang: crate::i18n::Lang) {
    /// The system's locale, kept for when another language is chosen.
    static SYSTEM: OnceLock<String> = OnceLock::new();
    static TRADITIONAL: AtomicBool = AtomicBool::new(false);
    let traditional = lang == crate::i18n::Lang::ZhHant;
    if TRADITIONAL.swap(traditional, Ordering::Relaxed) == traditional {
        return;
    }
    let Ok(mut system) = iced::advanced::graphics::text::font_system().write() else {
        return;
    };
    let fonts = system.raw();
    let before = SYSTEM.get_or_init(|| fonts.locale().to_string());
    fonts.set_locale(if traditional { "zh-Hant" } else { before });
}

/// The faces as the app's builder takes them.
pub fn sources() -> impl Iterator<Item = Cow<'static, [u8]>> {
    ALL.into_iter().map(Cow::Borrowed)
}

#[cfg(test)]
mod tests {
    /// Chinese is drawn in the forms of the script it is read in: the face
    /// for `骨` is another for a reader of Traditional, by the script's tag
    /// alone, and back again for another reader.
    #[test]
    fn traditional_chinese_is_drawn_in_its_own_forms() {
        use iced::advanced::graphics::text::cosmic_text as ct;
        super::load();
        // A shaper of this test's own: the tests beside it share the app's.
        let db = iced::advanced::graphics::text::font_system()
            .write()
            .expect("the font system")
            .raw()
            .db()
            .clone();
        let has = |name: &str| {
            db.faces()
                .any(|f| f.families.iter().any(|(family, _)| family == name))
        };
        let (simplified, traditional) = if cfg!(target_os = "macos") {
            ("PingFang SC", "PingFang TC")
        } else {
            ("Noto Sans CJK SC", "Noto Sans CJK TC")
        };
        if !has(simplified) || !has(traditional) {
            // Nothing to tell apart on a machine without both.
            return;
        }
        let mut fonts = ct::FontSystem::new_with_locale_and_db("en-US".into(), db);
        for (locale, wanted) in [
            ("en-US", simplified),
            ("zh-Hant", traditional),
            ("zh-Hans", simplified),
            ("zh_Hant_XX", traditional),
            ("en-US", simplified),
        ] {
            fonts.set_locale(locale);
            let mut buffer = ct::Buffer::new(&mut fonts, ct::Metrics::new(14.0, 18.0));
            let attrs = ct::Attrs::new().family(ct::Family::Name("Inter"));
            buffer.set_text(&mut fonts, "骨", &attrs, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut fonts, false);
            let face = buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter().map(|g| g.font_id))
                .next()
                .expect("a glyph");
            let face = fonts.db().face(face).expect("its face");
            assert!(
                face.families.iter().any(|(family, _)| family == wanted),
                "{locale}: {:?}",
                face.families
            );
        }
    }

    /// Italic words in Chinese are drawn with a face that has them: CJK
    /// faces have no italic, and asked only of italic faces the shaper
    /// found none — Ask's failure line in Chinese was all boxes.
    #[test]
    fn italic_chinese_finds_a_face_with_its_letters() {
        use iced::advanced::graphics::text::cosmic_text as ct;
        super::load();
        let mut system = iced::advanced::graphics::text::font_system()
            .write()
            .expect("the font system");
        let fonts = system.raw();
        let has_cjk = fonts
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(name, _)| name.contains("CJK")));
        if !has_cjk {
            // Nothing to find on a machine with no CJK face.
            return;
        }
        let mut buffer = ct::Buffer::new(fonts, ct::Metrics::new(14.0, 18.0));
        for style in [ct::Style::Normal, ct::Style::Italic] {
            let attrs = ct::Attrs::new()
                .family(ct::Family::Name("Inter"))
                .style(style);
            buffer.set_text(fonts, "无法回答：AI", &attrs, ct::Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let glyphs: Vec<u16> = buffer
                .layout_runs()
                .flat_map(|run| run.glyphs.iter().map(|g| g.glyph_id))
                .collect();
            assert!(
                !glyphs.is_empty() && glyphs.iter().all(|&g| g != 0),
                "{style:?}: a glyph with no face: {glyphs:?}"
            );
        }
    }
}
