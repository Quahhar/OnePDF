//! Why a save did less than the user asked.
//!
//! `SHIP.md` task 18. `AGENTS.md` §5's refusals are correct decisions and were
//! **invisible**: the codec returned an error string or quietly preserved a
//! part, and no host could tell a user why. §2.7's rule is that an absent
//! capability is *visibly* absent — a save that silently does less than the
//! user asked is the worst failure mode this codebase can have, because the
//! user finds out from a counterparty rather than from us.
//!
//! So every refusal has a **kind** a host can branch on and a **message** it
//! can show. The kind is what makes a UI able to say *"this file's signature
//! will be broken — save a copy instead?"* rather than printing a sentence.

/// What kind of thing was refused.
///
/// A closed set, so a host can decide what to do about each rather than match
/// on prose. Anything new gets a variant here rather than being folded into
/// [`RefusalKind::Other`], which exists only so an older host still compiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    /// A structural change this format's writer cannot make — adding or
    /// removing cells in a foreign ODS, for one.
    StructuralEdit,
    /// The format can be read but not written at all: `.xlsb`.
    FormatIsReadOnly,
    /// A value cannot survive this format's escaping — a CSV cell holding a
    /// tab or a line break, where writing it would move data between columns.
    ValueCannotBeRepresented,
    /// The file is signed, and saving it invalidates the signature.
    SignatureWillBreak,
    /// A cell would become an executable formula in another application.
    FormulaInjection,
    /// A part Titan preserves but cannot modify.
    PartPreservedNotEdited,
    /// The file changed on disk while it was open here, so saving would
    /// replace somebody else's work rather than merge with it.
    SourceChangedOnDisk,
    /// A precision or fidelity compromise the user should know about.
    Approximation,
    /// Typed input does not satisfy a spreadsheet data-validation rule.
    ValidationFailure,
    Other,
}

impl RefusalKind {
    /// A stable machine-readable name, for a host that logs or localises.
    pub fn slug(self) -> &'static str {
        match self {
            RefusalKind::StructuralEdit => "structural-edit",
            RefusalKind::FormatIsReadOnly => "format-is-read-only",
            RefusalKind::ValueCannotBeRepresented => "value-cannot-be-represented",
            RefusalKind::SignatureWillBreak => "signature-will-break",
            RefusalKind::FormulaInjection => "formula-injection",
            RefusalKind::PartPreservedNotEdited => "part-preserved-not-edited",
            RefusalKind::SourceChangedOnDisk => "source-changed-on-disk",
            RefusalKind::Approximation => "approximation",
            RefusalKind::ValidationFailure => "validation-failure",
            RefusalKind::Other => "other",
        }
    }
}

/// One thing that was refused, or done differently than asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: RefusalKind,
    /// Worded for a user, not a log: it is going on a screen.
    pub message: String,
    /// Where it applies, when that is knowable: a sheet name, a part name.
    pub subject: Option<String>,
    /// Whether the save went ahead anyway. A warning is not a refusal, and
    /// showing them the same way teaches users to dismiss both.
    pub blocking: bool,
}

impl Refusal {
    pub fn new(kind: RefusalKind, message: impl Into<String>) -> Self {
        Refusal {
            kind,
            message: message.into(),
            subject: None,
            blocking: true,
        }
    }

    /// A refusal that did not stop the save.
    pub fn warning(kind: RefusalKind, message: impl Into<String>) -> Self {
        Refusal {
            blocking: false,
            ..Refusal::new(kind, message)
        }
    }

    pub fn about(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }
}

/// Whether exported text would be read as a formula by a spreadsheet opening
/// it.
///
/// A CSV cell beginning `=`, `+`, `-` or `@` becomes an executable formula
/// when the file is opened in Excel — including `=cmd|'/c calc'!A1`, which is
/// a command, not a calculation. It is a known attack class with a cheap fix,
/// and the fix is only cheap if the export knows to apply it.
///
/// `-` is on the list and is the awkward one: `-5` is an ordinary negative
/// number and must not be mangled, so a value that parses as a number is left
/// alone.
pub fn is_formula_injection(value: &str) -> bool {
    let trimmed = value.trim_start_matches(['\t', '\r', ' ']);
    let Some(first) = trimmed.chars().next() else {
        return false;
    };
    if !matches!(first, '=' | '+' | '-' | '@') {
        return false;
    }
    // A number is a number, whatever sign it carries.
    trimmed.parse::<f64>().is_err()
}

/// The same text, made inert for export.
///
/// Prefixed with a single quote, which is the convention every spreadsheet
/// understands as *this is text* — and which Excel strips again on display, so
/// the user sees what they wrote.
pub fn neutralize(value: &str) -> String {
    if is_formula_injection(value) {
        format!("'{value}")
    } else {
        value.to_string()
    }
}
