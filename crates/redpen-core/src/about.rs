//! The third-party list of the About screen (docs/modules/10-packaging-and-release.md): the
//! table rows of `THIRD_PARTY.md`, read by one pure function. The app's build script runs it
//! over the file and embeds the rows, so the screen and the file cannot drift apart, and a test
//! compares the two.
//!
//! This file uses nothing but the standard library and `serde`'s derive, because the build
//! script compiles it on its own.

use serde::Serialize;

/// One row of `THIRD_PARTY.md`: a library, tool, model or other item Redpen uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThirdParty {
    /// The row's first cell, as written (backticks kept).
    pub name: String,
    /// The cell under the `Licence` heading; empty when the table has no such column.
    pub licence: String,
    /// The row's last cell: what the item is used for.
    pub used_for: String,
    /// The `## ` heading the table stands under.
    pub section: String,
}

/// The cells of a table line (`| a | b |`), each trimmed; `None` for any other line.
fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.trim().strip_prefix('|')?;
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    Some(inner.split('|').map(str::trim).collect())
}

/// Whether these cells are a table's rule line (`|---|:---:|`).
fn is_rule(cells: &[&str]) -> bool {
    cells
        .iter()
        .all(|c| !c.is_empty() && c.contains('-') && c.chars().all(|ch| ch == '-' || ch == ':'))
}

/// Every table row of `markdown`, in the file's order. A row is a table line under a `## `
/// heading (its `section`) that is neither the table's header nor its rule line; the first cell
/// is `name`, the cell under the header's `Licence` is `licence`, the last cell is `used_for`,
/// each trimmed, with backticks kept. A table ends at the first line that is not a table line.
pub fn parse_third_party(markdown: &str) -> Vec<ThirdParty> {
    let mut rows = Vec::new();
    let mut section: Option<&str> = None;
    // The index of the `Licence` column of the table being read; `None` outside a table.
    let mut table: Option<Option<usize>> = None;
    for line in markdown.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            section = Some(heading.trim());
            table = None;
            continue;
        }
        let Some(cells) = cells(line) else {
            table = None;
            continue;
        };
        let Some(section) = section else { continue };
        match table {
            None => {
                table = Some(cells.iter().position(|c| c.eq_ignore_ascii_case("licence")));
            }
            Some(_) if is_rule(&cells) => {}
            Some(licence) => rows.push(ThirdParty {
                name: cells.first().copied().unwrap_or_default().to_string(),
                licence: licence
                    .and_then(|i| cells.get(i).copied())
                    .unwrap_or_default()
                    .to_string(),
                used_for: cells.last().copied().unwrap_or_default().to_string(),
                section: section.to_string(),
            }),
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# Third-party software

| Not | Licence | Under a section |
|---|---|---|
| ignored | MIT | this table stands under no `## ` heading |

## Rust crates (crates.io)

Some words before the table.

| Crate | Licence | Used for |
|---|---|---|
| tauri | Apache-2.0 OR MIT | The desktop shell: tray, windows, commands |
|  `harper-core`  | Apache-2.0 | Checking, pinned at `=3.0.0` |

## Models

| Item | Licence | Source | Used for |
|:---|:---:|---|---:|
| A tagger | Apache-2.0 | the `harper-brill` crate | Tagging words |

## Datasets

None yet.

## Other

| Item | Note |
|---|---|
| `icons/*` | The app's own images |
";

    fn row(name: &str, licence: &str, used_for: &str, section: &str) -> ThirdParty {
        ThirdParty {
            name: name.into(),
            licence: licence.into(),
            used_for: used_for.into(),
            section: section.into(),
        }
    }

    #[test]
    fn rows_are_read_with_their_section_and_cells() {
        assert_eq!(
            parse_third_party(SAMPLE),
            [
                row(
                    "tauri",
                    "Apache-2.0 OR MIT",
                    "The desktop shell: tray, windows, commands",
                    "Rust crates (crates.io)"
                ),
                row(
                    "`harper-core`",
                    "Apache-2.0",
                    "Checking, pinned at `=3.0.0`",
                    "Rust crates (crates.io)"
                ),
                row("A tagger", "Apache-2.0", "Tagging words", "Models"),
                // No `Licence` column: the licence is empty, the last cell is still the use.
                row("`icons/*`", "", "The app's own images", "Other"),
            ]
        );
    }

    #[test]
    fn text_without_a_table_has_no_rows() {
        assert!(parse_third_party("").is_empty());
        assert!(parse_third_party("## Datasets\n\nNone yet.\n").is_empty());
        // A header and a rule with no row below them.
        assert!(parse_third_party("## Tools\n\n| Tool | Licence |\n|---|---|\n").is_empty());
    }

    #[test]
    fn a_table_ends_at_the_first_other_line() {
        let text =
            "## A\n\n| N | Licence | U |\n|---|---|---|\n| a | MIT | x |\n\n| b | ISC | y |\n";
        // The second block is a new table: its first line is a header, not a row.
        assert_eq!(parse_third_party(text), [row("a", "MIT", "x", "A")]);
    }

    #[test]
    fn windows_line_endings_read_the_same() {
        let text = "## A\r\n\r\n| N | Licence | U |\r\n|---|---|---|\r\n| a | MIT | x |\r\n";
        assert_eq!(parse_third_party(text), [row("a", "MIT", "x", "A")]);
    }

    #[test]
    fn the_real_file_lists_the_shell_and_the_checker() {
        let text = include_str!("../../../THIRD_PARTY.md");
        let rows = parse_third_party(text);
        let find = |name: &str| rows.iter().find(|r| r.name == name);
        let tauri = find("tauri").expect("a tauri row");
        assert_eq!(tauri.licence, "Apache-2.0 OR MIT");
        assert_eq!(tauri.section, "Rust crates (crates.io)");
        assert_eq!(
            find("harper-core").expect("a harper row").licence,
            "Apache-2.0"
        );
        assert!(
            rows.iter()
                .all(|r| !r.name.is_empty() && !r.section.is_empty())
        );
        assert!(
            rows.iter()
                .all(|r| r.name != "Crate" && !r.name.starts_with("---"))
        );
    }
}
