// SPDX-License-Identifier: GPL-3.0-or-later
use prost::Message;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Default, Serialize, PartialEq, Eq)]
pub struct Labels {
    pub guilds: BTreeMap<u64, Label>,
    pub folders: BTreeMap<u64, String>,
    pub dms: BTreeMap<u64, Label>,
}

#[derive(Serialize, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub muted: bool,
    pub badge: String,
}

pub fn badge(features: &str, tier: i64) -> &'static str {
    let has = |key| features.split(',').any(|feature| feature == key);
    if has("VERIFIED") {
        "✓"
    } else if has("PARTNERED") {
        "∞"
    } else if tier > 0 {
        "♦"
    } else {
        ""
    }
}

// The settings.preloaded cache row is binary PreloadedUserSettings.
// Decode only the folder fields. The wrapper messages distinguish a missing
// folder ID (an ungrouped guild) from a real folder.
#[derive(Message)]
struct Settings {
    #[prost(message, optional, tag = "14")]
    folders: Option<Folders>,
}
#[derive(Message)]
struct Folders {
    #[prost(message, repeated, tag = "1")]
    entries: Vec<Folder>,
}
#[derive(Message)]
struct Folder {
    #[prost(fixed64, repeated, tag = "1")]
    guilds: Vec<u64>,
    #[prost(message, optional, tag = "2")]
    id: Option<i64>,
    #[prost(message, optional, tag = "3")]
    name: Option<String>,
}

impl Labels {
    pub fn read_folders(&mut self, data: &[u8]) -> Result<(), prost::DecodeError> {
        let Some(folders) = Settings::decode(data)?.folders else {
            return Ok(());
        };
        for folder in folders.entries {
            let Some(id) = folder.id else { continue };
            let name = folder
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| {
                    folder
                        .guilds
                        .iter()
                        .filter_map(|id| self.guilds.get(id))
                        .map(|guild| guild.name.as_str())
                        .take(3)
                        .collect::<Vec<_>>()
                        .join(", ")
                });
            if !name.is_empty() {
                self.folders.insert(id.cast_unsigned(), name);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn badges_have_the_original_priority() {
        assert_eq!(badge("PARTNERED,VERIFIED", 2), "✓");
        assert_eq!(badge("PARTNERED", 2), "∞");
        assert_eq!(badge("NOT_VERIFIED", 2), "♦");
        assert_eq!(badge("", 0), "");
    }

    #[test]
    fn handles_wrappers_ungrouped_guilds_and_unnamed_folders() {
        let mut labels = Labels::default();
        labels.guilds.insert(
            42,
            Label {
                name: "Art".into(),
                muted: false,
                badge: String::new(),
            },
        );
        let data = Settings {
            folders: Some(Folders {
                entries: vec![
                    Folder {
                        guilds: vec![42],
                        ..Default::default()
                    },
                    Folder {
                        id: Some(-1),
                        guilds: vec![41, 42],
                        name: Some(" ".into()),
                    },
                    Folder {
                        id: Some(33),
                        name: Some("Rust 🎨".into()),
                        ..Default::default()
                    },
                ],
            }),
        }
        .encode_to_vec();
        labels.read_folders(&data).unwrap();
        assert_eq!(
            labels.folders,
            BTreeMap::from([(u64::MAX, "Art".into()), (33, "Rust 🎨".into())])
        );
        assert!(labels.read_folders(&[0x72, 0x7f]).is_err());
    }
}
