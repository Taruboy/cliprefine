//! Types shared with the frontend.

use serde::{Deserialize, Serialize};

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
