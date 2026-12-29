// Mirrors src-tauri/src/dto.rs.

export type ContentType =
  | "plain_text"
  | "rich_text"
  | "url"
  | "code_json"
  | "color"
  | "timestamp"
  | "image";

export type Filter = "all" | "url" | "code_json" | "color" | "image" | "pinned";

export interface ClipboardItemDto {
  id: number;
  content_type: ContentType;
  preview_snippet: string;
  thumb_path: string | null;
  metadata_json: string;
  has_refinement: boolean;
  is_sensitive: boolean;
  source_app_name: string | null;
  source_app_exe: string | null;
  is_pinned: boolean;
  last_used_at: number;
}

export interface DiffSegment {
  kind: "equal" | "delete" | "insert";
  text: string;
}

export interface RefineActionDto {
  id: string;
  label: string;
  is_default: boolean;
}

export interface ItemPreviewDto {
  id: number;
  content_type: ContentType;
  raw_text: string | null;
  image_path: string | null;
  default_refined_text: string | null;
  // Empty when nothing changes and when the text is too large to compare.
  diff_segments: DiffSegment[];
  actions: RefineActionDto[];
  is_sensitive: boolean;
}

export type PasteMode =
  | { type: "Raw" }
  | { type: "SmartDefault" }
  | { type: "PlainText" }
  | { type: "CopyOnly" }
  | { type: "Action"; action_id: string };

// "copied" means that the item is on the clipboard but was not pasted.
export type PasteOutcome = "pasted" | "copied";

export type Theme = "system" | "light" | "dark";

export interface AppSettingsDto {
  shortcut: string;
  theme: Theme;
  max_items: number;
  retention_days: number;
  paste_delay_ms: number;
  autostart: boolean;
  excluded_apps: string[];
}
