//! Types for reviewdog's rdjsonl (newline-delimited JSON) diagnostic format.
//!
//! Mirrors the protobuf schema at
//! <https://github.com/reviewdog/reviewdog/blob/master/proto/rdf/reviewdog.proto>.
//! One [`Diagnostic`] per line of `rdjsonl` output.

use serde::{Deserialize, Serialize};

/// A single reviewdog diagnostic. Serializes as one line of rdjsonl.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Diagnostic {
    /// Human-readable description of the problem.
    pub message: String,

    /// Where in the source tree the diagnostic applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,

    /// Severity of the diagnostic. Defaults to `UnknownSeverity` which
    /// reviewdog treats as a warning.
    #[serde(skip_serializing_if = "is_unknown_severity", default)]
    pub severity: Severity,

    /// Producer of the diagnostic (e.g. the name and homepage of this tool).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,

    /// Rule or check identifier the diagnostic corresponds to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<Code>,

    /// Suggested edits that would fix the problem.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub suggestions: Vec<Suggestion>,

    /// Raw text that produced this diagnostic (e.g. the linter's own line),
    /// retained for debugging.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub original_output: String,

    /// Additional locations referenced by the diagnostic.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub related_locations: Vec<RelatedLocation>,
}

fn is_unknown_severity(s: &Severity) -> bool {
    matches!(s, Severity::UnknownSeverity)
}

/// Severity levels accepted by reviewdog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    /// No severity provided. reviewdog falls back to a default (warning).
    #[default]
    UnknownSeverity,
    /// An error-level diagnostic.
    Error,
    /// A warning-level diagnostic.
    Warning,
    /// An informational diagnostic.
    Info,
}

/// A location in a source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Location {
    /// Path to the file, relative to the project root when possible.
    pub path: String,

    /// Range the diagnostic covers. Omit for whole-file diagnostics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Range>,
}

/// A range in a source file. Both endpoints use 1-based line and column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Range {
    /// Start position (inclusive).
    pub start: Position,
    /// End position (exclusive). Omit for a point range.
    #[serde(skip_serializing_if = "is_zero_position", default)]
    pub end: Position,
}

fn is_zero_position(p: &Position) -> bool {
    p.line == 0 && p.column == 0
}

/// A position in a source file, 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Position {
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number. `0` is treated as unset by reviewdog.
    #[serde(skip_serializing_if = "is_zero_u32", default)]
    pub column: u32,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

/// Producer of a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Source {
    /// Short name of the tool.
    pub name: String,
    /// Homepage or documentation URL.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub url: String,
}

/// Rule identifier associated with a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Code {
    /// Rule id (e.g. `field-casing`).
    pub value: String,
    /// Optional documentation URL for the rule.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub url: String,
}

/// A fix suggestion that replaces `range` with `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Suggestion {
    /// Range to replace.
    pub range: Range,
    /// Replacement text.
    pub text: String,
}

/// An additional location referenced by a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RelatedLocation {
    /// Human-readable description of the related location.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub message: String,
    /// The location itself.
    pub location: Location,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_minimal_diagnostic() {
        let d = Diagnostic {
            message: "boom".into(),
            severity: Severity::Error,
            ..Default::default()
        };
        let s = serde_json::to_string(&d).unwrap();
        assert_eq!(s, r#"{"message":"boom","severity":"ERROR"}"#);
    }

    #[test]
    fn omits_unknown_severity() {
        let d = Diagnostic {
            message: "x".into(),
            ..Default::default()
        };
        let s = serde_json::to_string(&d).unwrap();
        assert_eq!(s, r#"{"message":"x"}"#);
    }

    #[test]
    fn serializes_full_diagnostic() {
        let d = Diagnostic {
            message: "Field name 'source' should be 'Source'".into(),
            location: Some(Location {
                path: "debian/control".into(),
                range: Some(Range {
                    start: Position { line: 1, column: 1 },
                    end: Position { line: 1, column: 7 },
                }),
            }),
            severity: Severity::Warning,
            source: Some(Source {
                name: "debian-lsp".into(),
                url: "https://github.com/jelmer/debian-lsp".into(),
            }),
            code: Some(Code {
                value: "field-casing".into(),
                url: String::new(),
            }),
            ..Default::default()
        };
        let v: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(v["severity"], "WARNING");
        assert_eq!(v["location"]["path"], "debian/control");
        assert_eq!(v["location"]["range"]["end"]["column"], 7);
        assert_eq!(v["code"]["value"], "field-casing");
        assert!(v.get("suggestions").is_none());
        assert!(v.get("related_locations").is_none());
    }

    #[test]
    fn roundtrips_via_serde() {
        let d = Diagnostic {
            message: "x".into(),
            location: Some(Location {
                path: "p".into(),
                range: Some(Range {
                    start: Position { line: 3, column: 5 },
                    end: Position { line: 3, column: 9 },
                }),
            }),
            severity: Severity::Info,
            suggestions: vec![Suggestion {
                range: Range {
                    start: Position { line: 3, column: 5 },
                    end: Position { line: 3, column: 9 },
                },
                text: "Source".into(),
            }],
            ..Default::default()
        };
        let s = serde_json::to_string(&d).unwrap();
        let back: Diagnostic = serde_json::from_str(&s).unwrap();
        assert_eq!(back, d);
    }
}
