//! The shared render core.
//!
//! Text layout used by every format Titan will support. DOCX pagination, PPTX
//! slide text and PDF page rendering are the same problem — font resolution,
//! shaping, line breaking, positioning — so it is solved once here rather than
//! three times in three codecs.
//!
//! Layout stops at a [`display_list::DisplayList`]: *where* each glyph goes,
//! not *how* it is painted. Choosing between a glyph atlas and page bitmaps is
//! a UI-time decision, and both read this same structure.

pub mod display_list;
pub mod fonts;
pub mod layout;
pub mod paragraph;
pub mod raster;

pub use display_list::{DisplayList, TextCase, TextStrike, TextUnderline, VerticalPosition};
pub use fonts::{FontFamily, FontStack};
pub use layout::{
    layout_rich_text, layout_text, LayoutOptions, StyledSpan, TextAlign, TextStyle, WrapMode,
};
pub use paragraph::{layout_paragraphs, LineSpacing, Paragraph, ParagraphMarker, ParagraphStyle};
pub use raster::{rasterize_rich_text, rasterize_text, RasterOptions, RgbaImage};
