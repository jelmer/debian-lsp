//! "Bump copyright years" code action for debian/copyright.
//!
//! Inspects the git history of `debian/` and, for each copyright holder in
//! the packaging (`Files: debian/*`) paragraph who has committed more
//! recently than their recorded copyright year, extends that holder's year
//! range up to the most recent year they contributed.
//!
//! The match is deliberately conservative: a copyright entry is only bumped
//! when its holder can be tied to a git contributor (by email, or failing
//! that by name), and only up to a year that contributor actually committed
//! in. Entries with no git match are left untouched.

use std::collections::HashMap;
use std::path::Path;

use crate::position::Source;
use tower_lsp_server::ls_types::*;

/// A copyright holder and the set of years they committed to `debian/`.
#[derive(Debug, Default, Clone)]
struct Contributor {
    /// Lower-cased email address, if known.
    email: Option<String>,
    /// Lower-cased author name.
    name: String,
    /// Most recent year this contributor touched `debian/`.
    latest_year: u32,
}

/// Collect, per contributor, the most recent year they committed a change
/// touching `debian/`.
///
/// Returns `None` if git isn't available or the directory isn't a
/// repository. Runs `git log` synchronously; callers in async contexts
/// should offload this to a blocking thread.
fn git_debian_contributors(root: &Path) -> Option<Vec<Contributor>> {
    let output = match std::process::Command::new("git")
        .arg("log")
        .arg("--format=%ad%x00%an%x00%ae")
        .arg("--date=format:%Y")
        .arg("--")
        .arg("debian")
        .current_dir(root)
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!("failed to run git log in {}: {e}", root.display());
            return None;
        }
    };
    if !output.status.success() {
        tracing::info!("git log failed in {} (not a git repo?)", root.display());
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    // Key contributors by (name, email) so two people who share neither
    // don't get merged, while the same person appearing under one identity
    // accumulates their latest year.
    let mut by_key: HashMap<(String, Option<String>), Contributor> = HashMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\0');
        let (Some(year), Some(name), Some(email)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(year) = year.trim().parse::<u32>() else {
            continue;
        };
        let name = name.trim().to_lowercase();
        let email = {
            let e = email.trim().to_lowercase();
            if e.is_empty() {
                None
            } else {
                Some(e)
            }
        };
        let entry = by_key
            .entry((name.clone(), email.clone()))
            .or_insert_with(|| Contributor {
                email: email.clone(),
                name: name.clone(),
                latest_year: 0,
            });
        entry.latest_year = entry.latest_year.max(year);
    }

    Some(by_key.into_values().collect())
}

/// A parsed copyright line: a leading run of years followed by the holder.
struct CopyrightEntry<'a> {
    /// The verbatim years prefix (e.g. `"2008, 2010-2014"`).
    years_text: &'a str,
    /// The holder text following the years (name and/or email).
    holder: &'a str,
    /// The largest year mentioned in the prefix.
    max_year: u32,
}

/// Split a copyright line into its leading years and the holder.
///
/// Recognises a prefix of four-digit years joined by `-` (ranges) and `,`
/// (separate years), e.g. `2008, 2010-2014 Foo Bar`. Returns `None` when
/// the line doesn't start with a year.
fn parse_copyright_entry(line: &str) -> Option<CopyrightEntry<'_>> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut max_year = 0u32;
    let mut last_year_end = 0;

    loop {
        // Skip separators between year tokens (commas, hyphens, spaces).
        while i < bytes.len() && matches!(bytes[i], b',' | b'-' | b' ' | b'\t') {
            i += 1;
        }
        // A year is exactly four ASCII digits.
        if i + 4 <= bytes.len() && bytes[i..i + 4].iter().all(u8::is_ascii_digit) {
            let is_boundary = i + 4 == bytes.len() || !bytes[i + 4].is_ascii_digit();
            if !is_boundary {
                break;
            }
            let year: u32 = line[i..i + 4].parse().ok()?;
            max_year = max_year.max(year);
            i += 4;
            last_year_end = i;
        } else {
            break;
        }
    }

    if max_year == 0 {
        return None;
    }

    let years_text = line[..last_year_end].trim_end();
    let holder = line[last_year_end..].trim_start();
    if holder.is_empty() {
        return None;
    }

    Some(CopyrightEntry {
        years_text,
        holder,
        max_year,
    })
}

/// Find the most recent year `holder` contributed to `debian/`, matching by
/// email first and then by name.
fn latest_year_for_holder(holder: &str, contributors: &[Contributor]) -> Option<u32> {
    let holder_lower = holder.to_lowercase();
    let holder_email = extract_email(&holder_lower);

    // Prefer an email match: it's the strongest identity signal.
    if let Some(email) = &holder_email {
        if let Some(c) = contributors
            .iter()
            .filter(|c| c.email.as_deref() == Some(email.as_str()))
            .max_by_key(|c| c.latest_year)
        {
            return Some(c.latest_year);
        }
    }

    // Fall back to a name match. Strip any `<...>` email so we compare the
    // name portion against the git author name.
    let name_part = match holder_lower.split_once('<') {
        Some((name, _)) => name.trim(),
        None => holder_lower.trim(),
    };
    if name_part.is_empty() {
        return None;
    }
    contributors
        .iter()
        .filter(|c| c.name == name_part)
        .max_by_key(|c| c.latest_year)
        .map(|c| c.latest_year)
}

/// Extract an `<email>` from a holder string, if present.
fn extract_email(holder: &str) -> Option<String> {
    let start = holder.find('<')?;
    let end = holder[start + 1..].find('>')? + start + 1;
    let email = holder[start + 1..end].trim();
    if email.is_empty() {
        None
    } else {
        Some(email.to_string())
    }
}

/// Rewrite a copyright line to extend its trailing year up to `target`.
///
/// `2018 Foo` -> `2018-2024 Foo`; `2010-2014 Foo` -> `2010-2024 Foo`.
/// Returns `None` if no change is needed (the line already reaches
/// `target` or beyond).
fn bump_entry(line: &str, target: u32) -> Option<String> {
    let entry = parse_copyright_entry(line)?;
    if entry.max_year >= target {
        return None;
    }

    // Replace the trailing year token with a range ending at `target`.
    // The trailing token is either `a-max` (extend to `a-target`) or a bare
    // `max` (extend to `max-target`).
    let years = entry.years_text;
    let new_years = match years.rsplit_once('-') {
        Some((head, last)) if last.trim() == entry.max_year.to_string() => {
            format!("{}-{}", head.trim_end(), target)
        }
        _ => format!("{years}-{target}"),
    };

    Some(format!("{new_years} {}", entry.holder))
}

/// Whether a `Files:` paragraph covers the Debian packaging (i.e. lists a
/// `debian/...` glob, or a catch-all `*`).
fn covers_debian(files: &[String]) -> bool {
    files
        .iter()
        .any(|f| f == "*" || f == "debian/*" || f.starts_with("debian/"))
}

/// Compute the new `Copyright` field value for a `Files: debian/*`
/// paragraph, bumping each holder's year up to their latest git
/// contribution. Returns `None` when nothing changes.
fn bump_paragraph_copyright(
    copyright_lines: &[String],
    contributors: &[Contributor],
) -> Option<Vec<String>> {
    let mut changed = false;
    let mut out = Vec::with_capacity(copyright_lines.len());
    for line in copyright_lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push(line.clone());
            continue;
        }
        let bumped = parse_copyright_entry(trimmed)
            .and_then(|entry| latest_year_for_holder(entry.holder, contributors))
            .and_then(|target| bump_entry(trimmed, target));
        match bumped {
            Some(new_line) => {
                out.push(new_line);
                changed = true;
            }
            None => out.push(line.clone()),
        }
    }
    if changed {
        Some(out)
    } else {
        None
    }
}

/// Generate a "Bump copyright years" code action for a copyright file.
///
/// Looks at the git history of `debian/` under `source_root` and offers to
/// extend the year ranges of holders in the packaging paragraph who have
/// committed more recently than their recorded year.
///
/// Runs `git log`; offload to a blocking thread from async contexts.
pub fn get_year_bump_action(
    uri: &Uri,
    src: Source<'_>,
    parsed: &debian_copyright::lossless::Parse,
    source_root: &Path,
) -> Option<CodeActionOrCommand> {
    let copyright = parsed.clone().to_result().ok()?;
    let contributors = git_debian_contributors(source_root)?;
    if contributors.is_empty() {
        return None;
    }

    let mut edits = Vec::new();
    for mut files in copyright.iter_files() {
        if !covers_debian(&files.files()) {
            continue;
        }
        let current = files.copyright();
        let Some(bumped) = bump_paragraph_copyright(&current, &contributors) else {
            continue;
        };
        let para_range = files.as_deb822().text_range();
        let bumped_refs: Vec<&str> = bumped.iter().map(String::as_str).collect();
        files.set_copyright(&bumped_refs);
        let lsp_range = src.text_range_to_lsp_range(para_range);
        edits.push(TextEdit {
            range: lsp_range,
            new_text: files.as_deb822().to_string(),
        });
    }

    if edits.is_empty() {
        return None;
    }

    let workspace_edit = WorkspaceEdit {
        changes: Some(vec![(uri.clone(), edits)].into_iter().collect()),
        ..Default::default()
    };

    Some(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Update copyright years for recent contributors".to_string(),
        kind: Some(CodeActionKind::REFACTOR),
        edit: Some(workspace_edit),
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_copyright_entry_single_year() {
        let entry = parse_copyright_entry("2018 John Doe <john@example.com>").unwrap();
        assert_eq!(entry.years_text, "2018");
        assert_eq!(entry.holder, "John Doe <john@example.com>");
        assert_eq!(entry.max_year, 2018);
    }

    #[test]
    fn test_parse_copyright_entry_range() {
        let entry = parse_copyright_entry("2010-2014 Jane Roe").unwrap();
        assert_eq!(entry.years_text, "2010-2014");
        assert_eq!(entry.holder, "Jane Roe");
        assert_eq!(entry.max_year, 2014);
    }

    #[test]
    fn test_parse_copyright_entry_comma_list() {
        let entry = parse_copyright_entry("2008, 2010-2014, 2018 Foo Bar").unwrap();
        assert_eq!(entry.years_text, "2008, 2010-2014, 2018");
        assert_eq!(entry.holder, "Foo Bar");
        assert_eq!(entry.max_year, 2018);
    }

    #[test]
    fn test_parse_copyright_entry_no_year() {
        assert!(parse_copyright_entry("John Doe <john@example.com>").is_none());
    }

    #[test]
    fn test_parse_copyright_entry_year_only() {
        assert!(parse_copyright_entry("2018").is_none());
    }

    #[test]
    fn test_bump_entry_single_year() {
        assert_eq!(
            bump_entry("2018 John Doe", 2024).unwrap(),
            "2018-2024 John Doe"
        );
    }

    #[test]
    fn test_bump_entry_existing_range() {
        assert_eq!(
            bump_entry("2010-2014 Jane Roe", 2024).unwrap(),
            "2010-2024 Jane Roe"
        );
    }

    #[test]
    fn test_bump_entry_comma_list() {
        assert_eq!(
            bump_entry("2008, 2018 Foo Bar", 2024).unwrap(),
            "2008, 2018-2024 Foo Bar"
        );
    }

    #[test]
    fn test_bump_entry_already_current() {
        assert!(bump_entry("2024 John Doe", 2024).is_none());
        assert!(bump_entry("2010-2025 John Doe", 2024).is_none());
    }

    #[test]
    fn test_extract_email() {
        assert_eq!(
            extract_email("john doe <john@example.com>").as_deref(),
            Some("john@example.com")
        );
        assert_eq!(extract_email("john doe").as_deref(), None);
    }

    #[test]
    fn test_latest_year_for_holder_email_match() {
        let contributors = vec![Contributor {
            email: Some("john@example.com".to_string()),
            name: "john doe".to_string(),
            latest_year: 2025,
        }];
        assert_eq!(
            latest_year_for_holder("John Doe <john@example.com>", &contributors),
            Some(2025)
        );
    }

    #[test]
    fn test_latest_year_for_holder_name_match() {
        let contributors = vec![Contributor {
            email: Some("other@example.com".to_string()),
            name: "jane roe".to_string(),
            latest_year: 2023,
        }];
        assert_eq!(
            latest_year_for_holder("Jane Roe <jane@elsewhere.org>", &contributors),
            Some(2023)
        );
    }

    #[test]
    fn test_latest_year_for_holder_no_match() {
        let contributors = vec![Contributor {
            email: Some("john@example.com".to_string()),
            name: "john doe".to_string(),
            latest_year: 2025,
        }];
        assert_eq!(
            latest_year_for_holder("Nobody Special <nobody@void.invalid>", &contributors),
            None
        );
    }

    #[test]
    fn test_bump_paragraph_copyright_conservative() {
        // Only the holder with a git match is bumped; the other is left as-is.
        let contributors = vec![Contributor {
            email: Some("john@example.com".to_string()),
            name: "john doe".to_string(),
            latest_year: 2025,
        }];
        let lines = vec![
            "2018 John Doe <john@example.com>".to_string(),
            "2015 Upstream Author <up@example.org>".to_string(),
        ];
        let bumped = bump_paragraph_copyright(&lines, &contributors).unwrap();
        assert_eq!(
            bumped,
            vec![
                "2018-2025 John Doe <john@example.com>".to_string(),
                "2015 Upstream Author <up@example.org>".to_string(),
            ]
        );
    }

    #[test]
    fn test_bump_paragraph_copyright_no_change() {
        let contributors = vec![Contributor {
            email: Some("john@example.com".to_string()),
            name: "john doe".to_string(),
            latest_year: 2018,
        }];
        let lines = vec!["2018 John Doe <john@example.com>".to_string()];
        assert!(bump_paragraph_copyright(&lines, &contributors).is_none());
    }

    #[test]
    fn test_covers_debian() {
        assert!(covers_debian(&["debian/*".to_string()]));
        assert!(covers_debian(&["*".to_string()]));
        assert!(covers_debian(&["debian/patches/*".to_string()]));
        assert!(!covers_debian(&["src/*".to_string()]));
    }

    fn git(root: &Path, args: &[&str], year: Option<&str>) {
        let mut cmd = std::process::Command::new("git");
        cmd.args(args).current_dir(root);
        if let Some(year) = year {
            let date = format!("{year}-06-01T12:00:00");
            cmd.env("GIT_AUTHOR_DATE", &date)
                .env("GIT_COMMITTER_DATE", &date);
        }
        cmd.env("GIT_AUTHOR_NAME", "John Doe")
            .env("GIT_AUTHOR_EMAIL", "john@example.com")
            .env("GIT_COMMITTER_NAME", "John Doe")
            .env("GIT_COMMITTER_EMAIL", "john@example.com")
            .output()
            .unwrap();
    }

    #[test]
    fn test_get_year_bump_action_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init"], None);

        std::fs::create_dir_all(root.join("debian")).unwrap();
        let copyright_text = "\
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/

Files: *
Copyright: 2024 Upstream Author <up@example.org>
License: MIT

Files: debian/*
Copyright: 2018 John Doe <john@example.com>
License: GPL-2+
";
        std::fs::write(root.join("debian/copyright"), copyright_text).unwrap();
        git(root, &["add", "."], None);
        git(root, &["commit", "-m", "Initial packaging"], Some("2023"));

        // A later change to debian/ by John Doe.
        std::fs::write(root.join("debian/rules"), "#!/usr/bin/make -f\n").unwrap();
        git(root, &["add", "."], None);
        git(root, &["commit", "-m", "Tweak rules"], Some("2025"));

        let parsed = debian_copyright::lossless::Parse::parse(copyright_text);
        let idx = crate::position::LineIndex::new(copyright_text);
        let src = Source::new(copyright_text, &idx);
        let uri: Uri = Uri::from_file_path(root.join("debian/copyright")).unwrap();

        let action =
            get_year_bump_action(&uri, src, &parsed, root).expect("expected a year-bump action");
        let CodeActionOrCommand::CodeAction(action) = action else {
            panic!("expected a CodeAction");
        };
        assert_eq!(
            action.title,
            "Update copyright years for recent contributors"
        );

        let changes = action.edit.unwrap().changes.unwrap();
        let edits = changes.get(&uri).unwrap();
        // Only the debian/* paragraph is rewritten.
        assert_eq!(edits.len(), 1);
        assert_eq!(
            edits[0].new_text,
            "Files: debian/*\nCopyright: 2018-2025 John Doe <john@example.com>\nLicense: GPL-2+\n"
        );
    }

    #[test]
    fn test_get_year_bump_action_no_match_no_action() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init"], None);

        std::fs::create_dir_all(root.join("debian")).unwrap();
        // The only debian/* holder isn't a git contributor, so nothing bumps.
        let copyright_text = "\
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/

Files: debian/*
Copyright: 2018 Someone Else <else@example.net>
License: GPL-2+
";
        std::fs::write(root.join("debian/copyright"), copyright_text).unwrap();
        git(root, &["add", "."], None);
        git(root, &["commit", "-m", "Initial packaging"], Some("2025"));

        let parsed = debian_copyright::lossless::Parse::parse(copyright_text);
        let idx = crate::position::LineIndex::new(copyright_text);
        let src = Source::new(copyright_text, &idx);
        let uri: Uri = Uri::from_file_path(root.join("debian/copyright")).unwrap();

        assert!(get_year_bump_action(&uri, src, &parsed, root).is_none());
    }
}
