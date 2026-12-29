//! Types shared with the frontend.

use serde::{Deserialize, Serialize};

use crate::shortcut;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    PlainText,
    RichText,
    Url,
    CodeJson,
    Color,
    Timestamp,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    All,
    Url,
    CodeJson,
    Color,
    Image,
    Pinned,
}

/// No `Debug`: it could print clipboard contents.
#[derive(Clone, Serialize)]
pub struct ClipboardItemDto {
    pub id: i64,
    pub content_type: ContentType,
    pub preview_snippet: String,
    pub thumb_path: Option<String>,
    pub metadata_json: String,
    pub has_refinement: bool,
    pub is_sensitive: bool,
    pub source_app_name: Option<String>,
    pub source_app_exe: Option<String>,
    pub is_pinned: bool,
    pub last_used_at: i64,
}

#[derive(Clone, Serialize)]
pub struct RefineActionDto {
    pub id: &'static str,
    pub label: &'static str,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Equal,
    Delete,
    Insert,
}

/// No `Debug`: it could print clipboard contents.
#[derive(Clone, Serialize)]
pub struct DiffSegment {
    pub kind: DiffKind,
    pub text: String,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type")]
pub enum PasteMode {
    /// The original with its formatting.
    Raw,
    /// The default refinement, always without formatting.
    SmartDefault,
    PlainText,
    /// Like `Raw`, but stays on the clipboard.
    CopyOnly,
    Action {
        action_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PasteOutcome {
    Pasted,
    Copied,
}

/// No `Debug`: it could print clipboard contents.
#[derive(Clone, Serialize)]
pub struct ItemPreviewDto {
    pub id: i64,
    pub content_type: ContentType,
    pub raw_text: Option<String>,
    pub image_path: Option<String>,
    pub default_refined_text: Option<String>,
    /// Empty when nothing changes and when the text is too large to compare.
    pub diff_segments: Vec<DiffSegment>,
    pub actions: Vec<RefineActionDto>,
    pub is_sensitive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Follows Windows.
    System,
    Light,
    Dark,
}

/// The settings that are stored as one value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub shortcut: String,
    pub theme: Theme,
    pub max_items: u32,
    pub retention_days: u32,
    pub paste_delay_ms: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: "Alt+V".into(),
            theme: Theme::System,
            max_items: 1000,
            retention_days: 30,
            paste_delay_ms: 40,
        }
    }
}

/// The list shows at most this many.
const MOST_ITEMS: u32 = 2000;
const MOST_DAYS: u32 = 365;

impl Settings {
    /// The defaults, but with the highest limits.
    pub fn keeping_the_most() -> Self {
        Self {
            max_items: MOST_ITEMS,
            retention_days: MOST_DAYS,
            ..Self::default()
        }
    }

    /// Whether the app can work with every value.
    pub fn is_valid(&self) -> bool {
        (100..=MOST_ITEMS).contains(&self.max_items)
            && (1..=MOST_DAYS).contains(&self.retention_days)
            && self.paste_delay_ms <= 1000
            && shortcut::parse(&self.shortcut).is_some()
    }
}

/// Everything on the settings screen.
#[derive(Clone, Serialize, Deserialize)]
pub struct AppSettingsDto {
    #[serde(flatten)]
    pub settings: Settings,
    /// Kept by Windows, not in the history.
    pub autostart: bool,
    pub excluded_apps: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_outside_the_limits_are_refused() {
        let changed = |change: fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            settings.is_valid()
        };
        assert!(Settings::default().is_valid());
        for change in [
            (|s| s.max_items = 100) as fn(&mut Settings),
            |s| s.max_items = 2000,
            |s| s.retention_days = 1,
            |s| s.retention_days = 365,
            |s| s.paste_delay_ms = 1000,
        ] {
            assert!(changed(change));
        }
        for change in [
            (|s| s.max_items = 99) as fn(&mut Settings),
            |s| s.max_items = 2001,
            |s| s.retention_days = 0,
            |s| s.retention_days = 366,
            |s| s.paste_delay_ms = 1001,
            |s| s.shortcut = "Alt+3".into(),
        ] {
            assert!(!changed(change));
        }
    }

    #[test]
    fn settings_are_flat_for_the_frontend() {
        let dto = AppSettingsDto {
            settings: Settings::default(),
            autostart: false,
            excluded_apps: vec!["keepass.exe".into()],
        };
        let json = serde_json::json!({
            "shortcut": "Alt+V",
            "theme": "system",
            "max_items": 1000,
            "retention_days": 30,
            "paste_delay_ms": 40,
            "autostart": false,
            "excluded_apps": ["keepass.exe"],
        });
        assert_eq!(serde_json::to_value(&dto).unwrap(), json);
        let read: AppSettingsDto = serde_json::from_value(json).unwrap();
        assert_eq!(read.settings, Settings::default());
    }
}
