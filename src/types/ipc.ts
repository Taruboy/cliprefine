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
