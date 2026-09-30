//! serde's `rename_all` rules, reproduced exactly.
//!
//! The TypeScript side names a field the way serde writes it on the wire, so
//! these must agree with serde character for character. They follow
//! `serde_derive::internals::case`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameRule {
    None,
    Lower,
    Upper,
    Pascal,
    Camel,
    Snake,
    ScreamingSnake,
    Kebab,
    ScreamingKebab,
}

impl RenameRule {
    pub fn parse(rule: &str) -> Option<Self> {
        Some(match rule {
            "lowercase" => Self::Lower,
            "UPPERCASE" => Self::Upper,
            "PascalCase" => Self::Pascal,
            "camelCase" => Self::Camel,
            "snake_case" => Self::Snake,
            "SCREAMING_SNAKE_CASE" => Self::ScreamingSnake,
            "kebab-case" => Self::Kebab,
            "SCREAMING-KEBAB-CASE" => Self::ScreamingKebab,
            _ => return None,
        })
    }

    /// A variant name (written in `PascalCase` in Rust) as serde writes it.
    pub fn apply_to_variant(self, variant: &str) -> String {
        match self {
            Self::None | Self::Pascal => variant.to_owned(),
            Self::Lower => variant.to_ascii_lowercase(),
            Self::Upper => variant.to_ascii_uppercase(),
            Self::Camel => lower_first(variant),
            Self::Snake => {
                let mut snake = String::new();
                for (i, ch) in variant.char_indices() {
                    if i > 0 && ch.is_uppercase() {
                        snake.push('_');
                    }
                    snake.push(ch.to_ascii_lowercase());
                }
                snake
            }
            Self::ScreamingSnake => Self::Snake.apply_to_variant(variant).to_ascii_uppercase(),
            Self::Kebab => Self::Snake.apply_to_variant(variant).replace('_', "-"),
            Self::ScreamingKebab => Self::ScreamingSnake
                .apply_to_variant(variant)
                .replace('_', "-"),
        }
    }

    /// A field name (written in `snake_case` in Rust) as serde writes it.
    pub fn apply_to_field(self, field: &str) -> String {
        match self {
            Self::None | Self::Lower | Self::Snake => field.to_owned(),
            Self::Upper | Self::ScreamingSnake => field.to_ascii_uppercase(),
            Self::Pascal => pascal(field),
            Self::Camel => lower_first(&pascal(field)),
            Self::Kebab => field.replace('_', "-"),
            Self::ScreamingKebab => field.to_ascii_uppercase().replace('_', "-"),
        }
    }
}

fn pascal(field: &str) -> String {
    let mut pascal = String::new();
    let mut capitalize = true;
    for ch in field.chars() {
        if ch == '_' {
            capitalize = true;
        } else if capitalize {
            pascal.push(ch.to_ascii_uppercase());
            capitalize = false;
        } else {
            pascal.push(ch);
        }
    }
    pascal
}

fn lower_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_ascii_lowercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// A Rust function or parameter name as the JavaScript side spells it:
/// the same camelCase the Dart bindings use.
pub fn js_name(rust_name: &str) -> String {
    RenameRule::Camel.apply_to_field(rust_name)
}

#[cfg(test)]
mod tests {
    use super::RenameRule;

    #[test]
    fn fields_follow_serde() {
        let camel = RenameRule::Camel;
        assert_eq!(camel.apply_to_field("page_index"), "pageIndex");
        assert_eq!(camel.apply_to_field("width_points"), "widthPoints");
        assert_eq!(camel.apply_to_field("x"), "x");
        assert_eq!(camel.apply_to_field("utf16_offset"), "utf16Offset");
        assert_eq!(RenameRule::Kebab.apply_to_field("page_index"), "page-index");
        assert_eq!(RenameRule::Pascal.apply_to_field("page_index"), "PageIndex");
    }

    #[test]
    fn variants_follow_serde() {
        let camel = RenameRule::Camel;
        assert_eq!(camel.apply_to_variant("HorizontalCenter"), "horizontalCenter");
        assert_eq!(camel.apply_to_variant("None"), "none");
        assert_eq!(RenameRule::Snake.apply_to_variant("StrikeOut"), "strike_out");
        assert_eq!(
            RenameRule::ScreamingKebab.apply_to_variant("StrikeOut"),
            "STRIKE-OUT"
        );
    }
}
