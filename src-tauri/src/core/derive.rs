//! Everything that is computed from a copied text.

use crate::core::refiner::{self, Source};
use crate::core::{classifier, sensitive};
use crate::dto::ContentType;

/// Raise this when the rules change, so that stored items are described again.
pub const VERSION: i64 = 1;

pub struct Derived {
    pub content_type: ContentType,
    pub metadata_json: String,
    pub preview_snippet: String,
    pub is_sensitive: bool,
    pub has_refinement: bool,
}

pub fn derive(text: &str, has_html: bool) -> Derived {
    let classified = classifier::classify(text, has_html);
    let content_type = classified.content_type;
    let secrets = sensitive::find(text, content_type);
    let hidden = if secrets.is_empty() {
        Vec::new()
    } else {
        // The list has no way to reveal, so a repeated secret must not show there either.
        sensitive::find_in_refined(text, content_type, text, &secrets)
    };
    let source = Source {
        content_type,
        text,
        has_html,
    };
    Derived {
        content_type,
        metadata_json: classified.metadata_json,
        preview_snippet: sensitive::preview(text, &hidden),
        is_sensitive: !secrets.is_empty(),
        has_refinement: refiner::refine_default(source).is_some(),
    }
}
