//! The About screen's command (docs/modules/10-packaging-and-release.md): `about_info`, the
//! version, the licence and the third-party list. The list is the table rows of
//! `THIRD_PARTY.md`, read by the build script with `redpen_core::about::parse_third_party` and
//! embedded, so the screen shows the list the build was made from and the app reads no file.

use redpen_core::about::ThirdParty;
use serde::Serialize;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/third_party.rs"));
}

/// What the About screen shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AboutInfo {
    /// This build's version, as `redpen --version` and the installer name it.
    pub version: String,
    /// Redpen's own licence.
    pub licence: String,
    /// Every row of `THIRD_PARTY.md`, in the file's order.
    pub third_party: Vec<ThirdParty>,
}

/// The rows embedded at build time.
pub fn third_party() -> Vec<ThirdParty> {
    embedded::THIRD_PARTY
        .iter()
        .map(|(name, licence, used_for, section)| ThirdParty {
            name: (*name).to_string(),
            licence: (*licence).to_string(),
            used_for: (*used_for).to_string(),
            section: (*section).to_string(),
        })
        .collect()
}

/// The About screen: version, licence, third-party list.
#[tauri::command]
pub fn about_info() -> AboutInfo {
    AboutInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        licence: env!("CARGO_PKG_LICENSE").to_string(),
        third_party: third_party(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::about::parse_third_party;

    #[test]
    fn the_list_is_the_rows_of_the_file() {
        let file = include_str!("../../../../THIRD_PARTY.md");
        let info = about_info();
        assert_eq!(info.third_party, parse_third_party(file));
        assert!(info.third_party.len() > 30);
        assert!(info.third_party.iter().any(|r| r.name == "harper-core"));
    }

    #[test]
    fn the_version_and_licence_are_this_build_s() {
        let info = about_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.licence, "MIT OR Apache-2.0");
        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value["licence"], "MIT OR Apache-2.0");
        let first = &value["third_party"][0];
        for field in ["name", "licence", "used_for", "section"] {
            assert!(first[field].is_string(), "{field}");
        }
        assert_eq!(value.as_object().unwrap().len(), 3);
    }
}
