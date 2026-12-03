//! The kind of value a field holds, from how it's written or the type its
//! line names (`docs/spec/data.toml#value-kinds`).

use crate::Field;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Whole,
    Fraction,
    Fixed,
    Bool,
    List,
    Quoted,
    Text,
}

impl ValueKind {
    /// The kind a line naming `ty` gives its value, if it's a type the
    /// data files name. `string` is unquoted text: shipped templates hold
    /// `string location = NULL` and the blocks using them write unquoted
    /// names there, which the game loads.
    pub fn of_type(ty: &str) -> Option<Self> {
        let kinds = [
            ("int", Self::Whole),
            ("float", Self::Fraction),
            ("fixed", Self::Fixed),
            ("bool", Self::Bool),
            ("string", Self::Text),
        ];
        (kinds.iter())
            .find(|(name, _)| ty.eq_ignore_ascii_case(name))
            .map(|(_, kind)| *kind)
    }

    /// The kind of an unquoted value, from how it's written.
    pub fn of_text(text: &str) -> Self {
        let text = text.trim();
        if text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("false") {
            return Self::Bool;
        }
        if let Some(kind) = number(text) {
            return kind;
        }
        let parts: Vec<&str> = text.split(',').map(str::trim).collect();
        if (2..=3).contains(&parts.len()) && parts.iter().all(|p| number(p).is_some()) {
            return Self::List;
        }
        Self::Text
    }
}

impl Field {
    /// The kind of value it holds, or none for a declaration without one.
    pub fn kind(&self) -> Option<ValueKind> {
        let value = self.value.as_deref()?;
        let typed = self.ty.as_deref().and_then(ValueKind::of_type);
        Some(match (typed, self.quoted) {
            (Some(kind), _) => kind,
            (None, true) => ValueKind::Quoted,
            (None, false) => ValueKind::of_text(value),
        })
    }
}

/// The kind of a single number, or none if `text` isn't one.
fn number(text: &str) -> Option<ValueKind> {
    let text = text.strip_prefix(['-', '+']).unwrap_or(text);
    if let Some(n) = text.strip_suffix('k') {
        return decimal(n).then_some(ValueKind::Fixed);
    }
    if let Some(n) = text.strip_suffix(['f', 'F']) {
        return decimal(n).then_some(ValueKind::Fraction);
    }
    if let Some(n) = text.strip_suffix('d') {
        return digits(n).then_some(ValueKind::Whole);
    }
    let n = text.strip_suffix('%').unwrap_or(text);
    if digits(n) {
        Some(ValueKind::Whole)
    } else {
        decimal(n).then_some(ValueKind::Fraction)
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit())
}

/// Digits with at most one `.` among them.
fn decimal(text: &str) -> bool {
    let (a, b) = text.split_once('.').unwrap_or((text, ""));
    (digits(a) || digits(b)) && (a.is_empty() || digits(a)) && (b.is_empty() || digits(b))
}

#[cfg(test)]
mod tests {
    use super::ValueKind::{self, *};

    #[test]
    fn kinds_follow_from_how_values_are_written() {
        let cases: [(&str, ValueKind); 17] = [
            ("2", Whole),
            ("-5", Whole),
            ("80%", Whole),
            ("3d", Whole),
            ("2.0", Fraction),
            (".5", Fraction),
            ("0.8%", Fraction),
            ("2f", Fraction),
            ("2k", Fixed),
            ("0.5k", Fixed),
            ("TRUE", Bool),
            ("false", Bool),
            ("1, 2", List),
            ("1,2.5, 3", List),
            ("abc", Text),
            ("200 }", Text),
            ("1e5", Text),
        ];
        for (text, kind) in cases {
            assert_eq!(ValueKind::of_text(text), kind, "{text}");
        }
    }
}
