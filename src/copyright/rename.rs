//! Rename support for license short-names in `debian/copyright`.

use debian_copyright::lossless::Parse;
use debian_copyright::LicenseExpr;
use tower_lsp_server::ls_types::{Position, Range, TextEdit};

use crate::position::Source;

/// Every license name on the first line of a `License` field, with its byte
/// range in the file. Later lines hold the license text, not names.
fn license_names<'a>(parse: &Parse, text: &'a str) -> Vec<(&'a str, usize, usize)> {
    let mut names = Vec::new();
    for paragraph in parse.tree().as_deb822().paragraphs() {
        let Some(value) = paragraph
            .get_entry("License")
            .and_then(|entry| entry.value_range())
        else {
            continue;
        };
        let start = usize::from(value.start());
        let synopsis = text[start..usize::from(value.end())]
            .lines()
            .next()
            .unwrap_or_default();
        for (name, range) in LicenseExpr::name_ranges(synopsis) {
            names.push((name, start + range.start, start + range.end));
        }
    }
    names
}

fn to_lsp_range(src: Source<'_>, start: usize, end: usize) -> Range {
    src.text_range_to_lsp_range(text_size::TextRange::new(
        (start as u32).into(),
        (end as u32).into(),
    ))
}

/// The license name under the cursor and the range it covers.
pub fn license_at_position(
    parse: &Parse,
    src: Source<'_>,
    position: Position,
) -> Option<(String, Range)> {
    let offset = usize::from(src.try_position_to_offset(position)?);
    license_names(parse, src.text)
        .into_iter()
        .find(|(_, start, end)| (*start..=*end).contains(&offset))
        .map(|(name, start, end)| (name.to_string(), to_lsp_range(src, start, end)))
}

/// Edits that rename the license under the cursor everywhere it is cited.
///
/// Returns `None` if the cursor is not on a license name, or if `new_name`
/// would not be read back as a single license name.
pub fn rename_license(
    parse: &Parse,
    src: Source<'_>,
    position: Position,
    new_name: &str,
) -> Option<Vec<TextEdit>> {
    match LicenseExpr::name_ranges(new_name).as_slice() {
        [(name, _)] if *name == new_name && !new_name.contains(['\n', ',']) => {}
        _ => return None,
    }
    let (old_name, _) = license_at_position(parse, src, position)?;
    Some(
        license_names(parse, src.text)
            .into_iter()
            .filter(|(name, _, _)| *name == old_name)
            .map(|(_, start, end)| TextEdit {
                range: to_lsp_range(src, start, end),
                new_text: new_name.to_string(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::LineIndex;

    const SAMPLE: &str = "\
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/

Files: *
Copyright: 2024 Alice
License: GPL-2 or MIT

Files: debian/*
Copyright: 2024 Bob
License: GPL-2+

License: GPL-2
 Text mentioning GPL-2.

License: GPL-2+
 Other text.
";

    /// Line and column of every edit made by renaming at `line`, `character`.
    fn edited(line: u32, character: u32, new_name: &str) -> Option<Vec<(u32, u32)>> {
        let parse = Parse::parse_relaxed(SAMPLE);
        let index = LineIndex::new(SAMPLE);
        let src = Source::new(SAMPLE, &index);
        let edits = rename_license(&parse, src, Position::new(line, character), new_name)?;
        Some(
            edits
                .iter()
                .map(|e| (e.range.start.line, e.range.start.character))
                .collect(),
        )
    }

    #[test]
    fn test_rename_from_standalone_paragraph_leaves_or_later_alone() {
        assert_eq!(edited(10, 10, "GPL-2.0"), Some(vec![(4, 9), (10, 9)]));
    }

    #[test]
    fn test_rename_from_compound_expression() {
        assert_eq!(edited(4, 18, "Expat"), Some(vec![(4, 18)]));
    }

    #[test]
    fn test_no_rename_outside_license_name() {
        assert_eq!(edited(11, 16, "Expat"), None);
        assert_eq!(edited(3, 2, "Expat"), None);
    }

    #[test]
    fn test_invalid_new_name_is_rejected() {
        assert_eq!(edited(4, 10, ""), None);
        assert_eq!(edited(4, 10, "MIT or BSD"), None);
    }
}
