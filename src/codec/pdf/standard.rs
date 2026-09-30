//! The standard 14 faces, and how wide their glyphs are.
//!
//! When the font a paragraph was set in cannot draw a character: a subset
//! holding only the glyphs the document already used, which is nearly every
//! font in a real PDF: the edited text is drawn in the standard face closest
//! to it: sans, serif or monospaced, upright or slanted, regular or bold. Every
//! viewer supplies these faces, so no font program is embedded. What has to be
//! right is `/Widths`: a viewer positions each glyph by the advance the file
//! states, and a table that disagrees with the face it draws either overlaps
//! the letters or opens gaps between them.
//!
//! The tables are WinAnsi codes 32–255 in thousandths of an em, read from the
//! metric-compatible Foxit replacement fonts that PDFium, and hayro, which
//! this crate renders with: draws these faces with. They agree with Adobe's
//! published core-14 metrics. A zero is a code WinAnsi leaves undefined.

use super::font::Font;

/// A face every PDF viewer can draw without an embedded program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StandardFace {
    Helvetica,
    HelveticaBold,
    HelveticaOblique,
    HelveticaBoldOblique,
    TimesRoman,
    TimesBold,
    TimesItalic,
    TimesBoldItalic,
    Courier,
    CourierBold,
    CourierOblique,
    CourierBoldOblique,
}

impl StandardFace {
    /// The face with this style.
    pub fn for_style(serif: bool, fixed_pitch: bool, bold: bool, italic: bool) -> Self {
        use StandardFace::*;
        match (fixed_pitch, serif, bold, italic) {
            (true, _, false, false) => Courier,
            (true, _, true, false) => CourierBold,
            (true, _, false, true) => CourierOblique,
            (true, _, true, true) => CourierBoldOblique,
            (false, true, false, false) => TimesRoman,
            (false, true, true, false) => TimesBold,
            (false, true, false, true) => TimesItalic,
            (false, true, true, true) => TimesBoldItalic,
            (false, false, false, false) => Helvetica,
            (false, false, true, false) => HelveticaBold,
            (false, false, false, true) => HelveticaOblique,
            (false, false, true, true) => HelveticaBoldOblique,
        }
    }

    /// The face closest to a font the document draws with.
    pub fn resembling(font: &Font) -> Self {
        Self::for_style(
            font.is_serif(),
            font.is_fixed_pitch(),
            font.is_bold(),
            font.is_italic(),
        )
    }

    /// The same family, bold and italic as asked.
    pub fn with_style(self, bold: bool, italic: bool) -> Self {
        Self::for_style(self.is_serif(), self.is_fixed_pitch(), bold, italic)
    }

    /// One face per standard family, in its plain style: what a font list
    /// offers, since the other three styles are the same family bold, slanted
    /// or both rather than fonts a reader would choose between.
    pub const FAMILIES: [Self; 3] = [Self::Helvetica, Self::TimesRoman, Self::Courier];

    /// The standard family a name stands for, by the name stripped of
    /// everything but its letters and digits and lowercased.
    ///
    /// The names a document, an operating system and a reader use for the same
    /// three designs differ: Helvetica is Arial on Windows, Times Roman is
    /// Times New Roman, Courier is Courier New, and a person picking a font
    /// types whichever they know. All of them reach the face the PDF actually
    /// has.
    pub fn family_named(normalized: &str) -> Option<Self> {
        match normalized {
            "helvetica" | "arial" | "arialmt" | "sansserif" | "sans" | "systemui" => {
                Some(Self::Helvetica)
            }
            "times" | "timesroman" | "timesnewroman" | "timesnewromanpsmt" | "serif" => {
                Some(Self::TimesRoman)
            }
            "courier" | "couriernew" | "couriernewpsmt" | "monospace" | "mono" => {
                Some(Self::Courier)
            }
            _ => None,
        }
    }

    pub fn base_font(self) -> &'static str {
        use StandardFace::*;
        match self {
            Helvetica => "Helvetica",
            HelveticaBold => "Helvetica-Bold",
            HelveticaOblique => "Helvetica-Oblique",
            HelveticaBoldOblique => "Helvetica-BoldOblique",
            TimesRoman => "Times-Roman",
            TimesBold => "Times-Bold",
            TimesItalic => "Times-Italic",
            TimesBoldItalic => "Times-BoldItalic",
            Courier => "Courier",
            CourierBold => "Courier-Bold",
            CourierOblique => "Courier-Oblique",
            CourierBoldOblique => "Courier-BoldOblique",
        }
    }

    /// The face named by a `/BaseFont`, when it is one of these.
    pub fn from_base_font(name: &str) -> Option<Self> {
        use StandardFace::*;
        [
            Helvetica,
            HelveticaBold,
            HelveticaOblique,
            HelveticaBoldOblique,
            TimesRoman,
            TimesBold,
            TimesItalic,
            TimesBoldItalic,
            Courier,
            CourierBold,
            CourierOblique,
            CourierBoldOblique,
        ]
        .into_iter()
        .find(|face| face.base_font() == name)
    }

    pub fn is_bold(self) -> bool {
        self.base_font().contains("Bold")
    }

    pub fn is_italic(self) -> bool {
        let name = self.base_font();
        name.contains("Italic") || name.contains("Oblique")
    }

    pub fn is_serif(self) -> bool {
        self.base_font().starts_with("Times")
    }

    pub fn is_fixed_pitch(self) -> bool {
        self.base_font().starts_with("Courier")
    }

    /// The page resource name Titan installs this face under.
    ///
    /// Helvetica keeps `TitanCanvas`, the name canvas text has always been
    /// written with, so a document edited before the other faces existed
    /// still recognises its own resource and reuses it.
    pub(crate) fn resource_stem(self) -> &'static str {
        use StandardFace::*;
        match self {
            Helvetica => "TitanCanvas",
            HelveticaBold => "TitanHelveticaBold",
            HelveticaOblique => "TitanHelveticaOblique",
            HelveticaBoldOblique => "TitanHelveticaBoldOblique",
            TimesRoman => "TitanTimesRoman",
            TimesBold => "TitanTimesBold",
            TimesItalic => "TitanTimesItalic",
            TimesBoldItalic => "TitanTimesBoldItalic",
            Courier => "TitanCourier",
            CourierBold => "TitanCourierBold",
            CourierOblique => "TitanCourierOblique",
            CourierBoldOblique => "TitanCourierBoldOblique",
        }
    }

    /// The advance of a WinAnsi code, in thousandths of an em.
    ///
    /// Every face answers from its table below; [`Font::helvetica_width`],
    /// which the canvas font dictionary is written from, answers from
    /// Helvetica's, so the two cannot drift.
    pub fn width(self, code: u32) -> f64 {
        use StandardFace::*;
        let table = match self {
            Helvetica => &HELVETICA,
            HelveticaBold => &HELVETICA_BOLD,
            HelveticaOblique => &HELVETICA_OBLIQUE,
            HelveticaBoldOblique => &HELVETICA_BOLD_OBLIQUE,
            TimesRoman => &TIMES_ROMAN,
            TimesBold => &TIMES_BOLD,
            TimesItalic => &TIMES_ITALIC,
            TimesBoldItalic => &TIMES_BOLD_ITALIC,
            Courier => &COURIER,
            CourierBold => &COURIER_BOLD,
            CourierOblique => &COURIER_OBLIQUE,
            CourierBoldOblique => &COURIER_BOLD_OBLIQUE,
        };
        match code {
            32..=255 => table[(code - 32) as usize] as f64,
            _ => 0.0,
        }
    }
}

/// `Helvetica`, WinAnsi codes 32-255, from Adobe's AFM for the face.
#[rustfmt::skip]
const HELVETICA: [u16; 224] = [
    278,  278,  355,  556,  556,  889,  667,  191,  333,  333,  389,  584,  278,  333,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  556,  556,  556,  278,  278,  584,  584,  584,  556,
    1015,  667,  667,  722,  722,  667,  611,  778,  722,  278,  500,  667,  556,  833,  722,  778,
    667,  778,  722,  667,  611,  722,  667,  944,  667,  667,  611,  278,  278,  278,  469,  556,
    333,  556,  556,  500,  556,  556,  278,  556,  556,  222,  222,  500,  222,  833,  556,  556,
    556,  556,  333,  500,  278,  556,  500,  722,  500,  500,  500,  334,  260,  334,  584,    0,
    556,    0,  222,  556,  333, 1000,  556,  556,  333, 1000,  667,  333, 1000,    0,  611,    0,
    0,  222,  222,  333,  333,  350,  556, 1000,  333, 1000,  500,  333,  944,    0,  500,  667,
    278,  333,  556,  556,  556,  556,  260,  556,  333,  737,  370,  556,  584,  333,  737,  333,
    400,  584,  333,  333,  333,  556,  537,  278,  333,  333,  365,  556,  834,  834,  834,  611,
    667,  667,  667,  667,  667,  667, 1000,  722,  667,  667,  667,  667,  278,  278,  278,  278,
    722,  722,  778,  778,  778,  778,  778,  584,  778,  722,  722,  722,  722,  667,  667,  611,
    556,  556,  556,  556,  556,  556,  889,  500,  556,  556,  556,  556,  278,  278,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  584,  611,  556,  556,  556,  556,  500,  556,  500,
];

/// `Helvetica-Bold`, WinAnsi codes 32-255.
#[rustfmt::skip]
const HELVETICA_BOLD: [u16; 224] = [
    278,  333,  474,  556,  556,  889,  722,  238,  333,  333,  389,  584,  278,  333,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  556,  556,  556,  333,  333,  584,  584,  584,  611,
    975,  722,  722,  722,  722,  667,  611,  778,  722,  278,  556,  722,  611,  833,  722,  778,
    667,  778,  722,  667,  611,  722,  667,  944,  667,  667,  611,  333,  278,  333,  584,  556,
    333,  556,  611,  556,  611,  556,  333,  611,  611,  278,  278,  556,  278,  889,  611,  611,
    611,  611,  389,  556,  333,  611,  556,  778,  556,  556,  500,  389,  280,  389,  584,    0,
    556,    0,  278,  556,  500, 1000,  556,  556,  333, 1000,  667,  333, 1000,    0,  611,    0,
    0,  278,  278,  500,  500,  350,  556, 1000,  333, 1000,  556,  333,  944,    0,  500,  667,
    278,  333,  556,  556,  556,  556,  280,  556,  333,  737,  370,  556,  584,  333,  737,  333,
    400,  584,  333,  333,  333,  611,  556,  278,  333,  333,  365,  556,  834,  834,  834,  611,
    722,  722,  722,  722,  722,  722, 1000,  722,  667,  667,  667,  667,  278,  278,  278,  278,
    722,  722,  778,  778,  778,  778,  778,  584,  778,  722,  722,  722,  722,  667,  667,  611,
    556,  556,  556,  556,  556,  556,  889,  556,  556,  556,  556,  556,  278,  278,  278,  278,
    611,  611,  611,  611,  611,  611,  611,  584,  611,  611,  611,  611,  611,  556,  611,  556,
];

/// `Helvetica-Oblique`, WinAnsi codes 32-255.
#[rustfmt::skip]
const HELVETICA_OBLIQUE: [u16; 224] = [
    278,  278,  355,  556,  556,  889,  667,  191,  333,  333,  389,  584,  278,  333,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  556,  556,  556,  278,  278,  584,  584,  584,  556,
    1015,  667,  667,  722,  722,  667,  611,  778,  722,  278,  500,  667,  556,  833,  722,  778,
    667,  778,  722,  667,  611,  722,  667,  944,  667,  667,  611,  278,  278,  278,  469,  556,
    333,  556,  556,  500,  556,  556,  278,  556,  556,  222,  222,  500,  222,  833,  556,  556,
    556,  556,  333,  500,  278,  556,  500,  722,  500,  500,  500,  334,  260,  334,  584,    0,
    556,    0,  222,  556,  333, 1000,  556,  556,  333, 1000,  667,  333, 1000,    0,  611,    0,
    0,  222,  222,  333,  333,  350,  556, 1000,  333, 1000,  500,  333,  944,    0,  500,  667,
    278,  333,  556,  556,  556,  556,  260,  556,  333,  737,  370,  556,  584,  333,  737,  333,
    400,  584,  333,  333,  333,  556,  537,  278,  333,  333,  365,  556,  834,  834,  834,  611,
    667,  667,  667,  667,  667,  667, 1000,  722,  667,  667,  667,  667,  278,  278,  278,  278,
    722,  722,  778,  778,  778,  778,  778,  584,  778,  722,  722,  722,  722,  667,  667,  611,
    556,  556,  556,  556,  556,  556,  889,  500,  556,  556,  556,  556,  278,  278,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  584,  611,  556,  556,  556,  556,  500,  556,  500,
];

/// `Helvetica-BoldOblique`, WinAnsi codes 32-255.
#[rustfmt::skip]
const HELVETICA_BOLD_OBLIQUE: [u16; 224] = [
    278,  333,  474,  556,  556,  889,  722,  238,  333,  333,  389,  584,  278,  333,  278,  278,
    556,  556,  556,  556,  556,  556,  556,  556,  556,  556,  333,  333,  584,  584,  584,  611,
    975,  722,  722,  722,  722,  667,  611,  778,  722,  278,  556,  722,  611,  833,  722,  778,
    667,  778,  722,  667,  611,  722,  667,  944,  667,  667,  611,  333,  278,  333,  584,  556,
    333,  556,  611,  556,  611,  556,  333,  611,  611,  278,  278,  556,  278,  889,  611,  611,
    611,  611,  389,  556,  333,  611,  556,  778,  556,  556,  500,  389,  280,  389,  584,    0,
    556,    0,  278,  556,  500, 1000,  556,  556,  333, 1000,  667,  333, 1000,    0,  611,    0,
    0,  278,  278,  500,  500,  350,  556, 1000,  333, 1000,  556,  333,  944,    0,  500,  667,
    278,  333,  556,  556,  556,  556,  280,  556,  333,  737,  370,  556,  584,  333,  737,  333,
    400,  584,  333,  333,  333,  611,  556,  278,  333,  333,  365,  556,  834,  834,  834,  611,
    722,  722,  722,  722,  722,  722, 1000,  722,  667,  667,  667,  667,  278,  278,  278,  278,
    722,  722,  778,  778,  778,  778,  778,  584,  778,  722,  722,  722,  722,  667,  667,  611,
    556,  556,  556,  556,  556,  556,  889,  556,  556,  556,  556,  556,  278,  278,  278,  278,
    611,  611,  611,  611,  611,  611,  611,  584,  611,  611,  611,  611,  611,  556,  611,  556,
];

/// `Times-Roman`, WinAnsi codes 32-255.
#[rustfmt::skip]
const TIMES_ROMAN: [u16; 224] = [
    250,  333,  408,  500,  500,  833,  778,  180,  333,  333,  500,  564,  250,  333,  250,  278,
    500,  500,  500,  500,  500,  500,  500,  500,  500,  500,  278,  278,  564,  564,  564,  444,
    921,  722,  667,  667,  722,  611,  556,  722,  722,  333,  389,  722,  611,  889,  722,  722,
    556,  722,  667,  556,  611,  722,  722,  944,  722,  722,  611,  333,  278,  333,  469,  500,
    333,  444,  500,  444,  500,  444,  333,  500,  500,  278,  278,  500,  278,  778,  500,  500,
    500,  500,  333,  389,  278,  500,  500,  722,  500,  500,  444,  480,  200,  480,  541,    0,
    500,    0,  333,  500,  444, 1000,  500,  500,  333, 1000,  556,  333,  889,    0,  611,    0,
    0,  333,  333,  444,  444,  350,  500, 1000,  333,  980,  389,  333,  722,    0,  444,  722,
    250,  333,  500,  500,  500,  500,  200,  500,  333,  760,  276,  500,  564,  333,  760,  333,
    400,  564,  300,  300,  333,  500,  453,  250,  333,  300,  310,  500,  750,  750,  750,  444,
    722,  722,  722,  722,  722,  722,  889,  667,  611,  611,  611,  611,  333,  333,  333,  333,
    722,  722,  722,  722,  722,  722,  722,  564,  722,  722,  722,  722,  722,  722,  556,  500,
    444,  444,  444,  444,  444,  444,  667,  444,  444,  444,  444,  444,  278,  278,  278,  278,
    500,  500,  500,  500,  500,  500,  500,  564,  500,  500,  500,  500,  500,  500,  500,  500,
];

/// `Times-Bold`, WinAnsi codes 32-255.
#[rustfmt::skip]
const TIMES_BOLD: [u16; 224] = [
    250,  333,  555,  500,  500, 1000,  833,  278,  333,  333,  500,  570,  250,  333,  250,  278,
    500,  500,  500,  500,  500,  500,  500,  500,  500,  500,  333,  333,  570,  570,  570,  500,
    930,  722,  667,  722,  722,  667,  611,  778,  778,  389,  500,  778,  667,  944,  722,  778,
    611,  778,  722,  556,  667,  722,  722, 1000,  722,  722,  667,  333,  278,  333,  581,  500,
    333,  500,  556,  444,  556,  444,  333,  500,  556,  278,  333,  556,  278,  833,  556,  500,
    556,  556,  444,  389,  333,  556,  500,  722,  500,  500,  444,  394,  220,  394,  520,    0,
    500,    0,  333,  500,  500, 1000,  500,  500,  333, 1000,  556,  333, 1000,    0,  667,    0,
    0,  333,  333,  500,  500,  350,  500, 1000,  333, 1000,  389,  333,  722,    0,  444,  722,
    250,  333,  500,  500,  500,  500,  220,  500,  333,  747,  300,  500,  570,  333,  747,  333,
    400,  570,  300,  300,  333,  556,  540,  250,  333,  300,  330,  500,  750,  750,  750,  500,
    722,  722,  722,  722,  722,  722, 1000,  722,  667,  667,  667,  667,  389,  389,  389,  389,
    722,  722,  778,  778,  778,  778,  778,  570,  778,  722,  722,  722,  722,  722,  611,  556,
    500,  500,  500,  500,  500,  500,  722,  444,  444,  444,  444,  444,  278,  278,  278,  278,
    500,  556,  500,  500,  500,  500,  500,  570,  500,  556,  556,  556,  556,  500,  556,  500,
];

/// `Times-Italic`, WinAnsi codes 32-255.
#[rustfmt::skip]
const TIMES_ITALIC: [u16; 224] = [
    250,  333,  420,  500,  500,  833,  778,  214,  333,  333,  500,  675,  250,  333,  250,  278,
    500,  500,  500,  500,  500,  500,  500,  500,  500,  500,  333,  333,  675,  675,  675,  500,
    920,  611,  611,  667,  722,  611,  611,  722,  722,  333,  444,  667,  556,  833,  667,  722,
    611,  722,  611,  500,  556,  722,  611,  833,  611,  556,  556,  389,  278,  389,  422,  500,
    333,  500,  500,  444,  500,  444,  278,  500,  500,  278,  278,  444,  278,  722,  500,  500,
    500,  500,  389,  389,  278,  500,  444,  667,  444,  444,  389,  400,  275,  400,  541,    0,
    500,    0,  333,  500,  556,  889,  500,  500,  333, 1000,  500,  333,  944,    0,  556,    0,
    0,  333,  333,  556,  556,  350,  500,  889,  333,  980,  389,  333,  667,    0,  389,  556,
    250,  389,  500,  500,  500,  500,  275,  500,  333,  760,  276,  500,  675,  333,  760,  333,
    400,  675,  300,  300,  333,  500,  523,  250,  333,  300,  310,  500,  750,  750,  750,  500,
    611,  611,  611,  611,  611,  611,  889,  667,  611,  611,  611,  611,  333,  333,  333,  333,
    722,  667,  722,  722,  722,  722,  722,  675,  722,  722,  722,  722,  722,  556,  611,  500,
    500,  500,  500,  500,  500,  500,  667,  444,  444,  444,  444,  444,  278,  278,  278,  278,
    500,  500,  500,  500,  500,  500,  500,  675,  500,  500,  500,  500,  500,  444,  500,  444,
];

/// `Times-BoldItalic`, WinAnsi codes 32-255.
#[rustfmt::skip]
const TIMES_BOLD_ITALIC: [u16; 224] = [
    250,  389,  555,  500,  500,  833,  778,  278,  333,  333,  500,  570,  250,  333,  250,  278,
    500,  500,  500,  500,  500,  500,  500,  500,  500,  500,  333,  333,  570,  570,  570,  500,
    832,  667,  667,  667,  722,  667,  667,  722,  778,  389,  500,  667,  611,  889,  722,  722,
    611,  722,  667,  556,  611,  722,  667,  889,  667,  611,  611,  333,  278,  333,  570,  500,
    333,  500,  500,  444,  500,  444,  333,  500,  556,  278,  278,  500,  278,  778,  556,  500,
    500,  500,  389,  389,  278,  556,  444,  667,  500,  444,  389,  348,  220,  348,  570,    0,
    500,    0,  333,  500,  500, 1000,  500,  500,  333, 1000,  556,  333,  944,    0,  611,    0,
    0,  333,  333,  500,  500,  350,  500, 1000,  333, 1000,  389,  333,  722,    0,  389,  611,
    250,  389,  500,  500,  500,  500,  220,  500,  333,  747,  266,  500,  606,  333,  747,  333,
    400,  570,  300,  300,  333,  576,  500,  250,  333,  300,  300,  500,  750,  750,  750,  500,
    667,  667,  667,  667,  667,  667,  944,  667,  667,  667,  667,  667,  389,  389,  389,  389,
    722,  722,  722,  722,  722,  722,  722,  570,  722,  722,  722,  722,  722,  611,  611,  500,
    500,  500,  500,  500,  500,  500,  722,  444,  444,  444,  444,  444,  278,  278,  278,  278,
    500,  556,  500,  500,  500,  500,  500,  570,  500,  556,  556,  556,  556,  444,  500,  444,
];

/// `Courier`, WinAnsi codes 32-255.
#[rustfmt::skip]
const COURIER: [u16; 224] = [
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,
    600,    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,    0,
    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
];

/// `Courier-Bold`, WinAnsi codes 32-255.
#[rustfmt::skip]
const COURIER_BOLD: [u16; 224] = [
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,
    600,    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,    0,
    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
];

/// `Courier-Oblique`, WinAnsi codes 32-255.
#[rustfmt::skip]
const COURIER_OBLIQUE: [u16; 224] = [
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,
    600,    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,    0,
    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
];

/// `Courier-BoldOblique`, WinAnsi codes 32-255.
#[rustfmt::skip]
const COURIER_BOLD_OBLIQUE: [u16; 224] = [
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,
    600,    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,    0,
    0,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,    0,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
    600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,  600,
];

#[cfg(test)]
mod tests {
    use super::StandardFace;

    #[test]
    fn widths_agree_with_the_published_core_metrics() {
        // A handful of values from Adobe's AFM files, spread across the faces
        // so a table shifted by one code or assigned to the wrong face fails.
        let expected = [
            (StandardFace::Helvetica, b'A', 667.0),
            (StandardFace::HelveticaBold, b'A', 722.0),
            (StandardFace::HelveticaBold, b'i', 278.0),
            (StandardFace::TimesRoman, b'a', 444.0),
            (StandardFace::TimesRoman, b' ', 250.0),
            (StandardFace::TimesBold, b'W', 1000.0),
            (StandardFace::TimesItalic, b'A', 611.0),
            (StandardFace::Courier, b'm', 600.0),
        ];
        for (face, code, width) in expected {
            assert_eq!(
                face.width(code as u32),
                width,
                "{} {:?}",
                face.base_font(),
                code as char
            );
        }
    }

    #[test]
    fn the_closest_face_follows_the_style() {
        assert_eq!(
            StandardFace::for_style(true, false, true, true),
            StandardFace::TimesBoldItalic
        );
        assert_eq!(
            StandardFace::for_style(false, true, false, false),
            StandardFace::Courier
        );
        assert_eq!(
            StandardFace::HelveticaBold.with_style(false, true),
            StandardFace::HelveticaOblique
        );
    }

    /// Helvetica-Oblique is Helvetica slanted: its Adobe metrics give every
    /// character the same advance. Helvetica is answered from a table of its
    /// own, so the two are held to each other code by code: an advance wrong
    /// in one is a gap or an overlap after that letter wherever it is drawn.
    #[test]
    fn helvetica_advances_are_its_obliques() {
        let wrong: Vec<String> = (32..=255u32)
            .filter(|code| {
                StandardFace::Helvetica.width(*code) != StandardFace::HelveticaOblique.width(*code)
            })
            .map(|code| {
                format!(
                    "{code} {:?}: {} not {}",
                    char::from_u32(code),
                    StandardFace::Helvetica.width(code),
                    StandardFace::HelveticaOblique.width(code)
                )
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "{}",
            wrong.join(
                "
"
            )
        );
    }
}
