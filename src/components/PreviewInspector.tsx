import type { ReactNode } from "react";
import { useClipboardStore } from "../store/useClipboardStore";
import type { ItemPreviewDto } from "../types/ipc";
import { DiffViewer } from "./DiffViewer";
import { TYPES } from "./HistoryItemCard";

// Drawing megabytes of text would freeze the window.
const MAX_SHOWN = 20_000;

const MINUTE = 60_000;
const DATE = new Intl.DateTimeFormat("ko-KR", { dateStyle: "medium", timeStyle: "short" });

function timeAgo(time: number) {
  const minutes = Math.floor((Date.now() - time) / MINUTE);
  if (minutes < 1) return "방금";
  if (minutes < 60) return `${minutes}분 전`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)}시간 전`;
  return DATE.format(time);
}

function Section({ title, isCode, children }: { title: string; isCode: boolean; children: ReactNode }) {
  return (
    <section>
      <h2 className="mb-1 font-semibold">{title}</h2>
      <p
        data-selectable
        className={`wrap-anywhere whitespace-pre-wrap select-text ${isCode ? "font-mono text-xs" : ""}`}
      >
        {children}
      </p>
    </section>
  );
}

/** Why there is no comparison, or nothing when there is one. */
function changeNote({ raw_text, default_refined_text, diff_segments }: ItemPreviewDto) {
  if (default_refined_text === null) return "정제할 내용이 없습니다.";
  if (default_refined_text === raw_text) return "글자는 그대로이고 서식만 지웁니다.";
  if (diff_segments.length === 0) return "글이 길어 바뀐 부분을 표시하지 않습니다.";
  return null;
}

function TextPreview({ preview }: { preview: ItemPreviewDto }) {
  const { content_type, raw_text, default_refined_text, diff_segments } = preview;
  const note = changeNote(preview);
  const result = default_refined_text ?? raw_text ?? "";
  const isCode = content_type === "code_json" || content_type === "url";
  return (
    <>
      {content_type === "color" && raw_text && (
        <div style={{ background: raw_text.trim() }} className="h-16 rounded border border-line" />
      )}
      {note ? (
        <p className="text-muted">{note}</p>
      ) : (
        <Section title="바뀌는 부분" isCode={isCode}>
          <DiffViewer segments={diff_segments} />
        </Section>
      )}
      {result.length > MAX_SHOWN && (
        <p className="text-muted">앞부분만 표시합니다. 붙여넣을 때는 전체가 들어갑니다.</p>
      )}
      <Section title={default_refined_text === null ? "원본" : "정제 결과"} isCode={isCode}>
        {result.slice(0, MAX_SHOWN)}
      </Section>
    </>
  );
}

export function PreviewInspector() {
  const item = useClipboardStore((store) => store.items.find(({ id }) => id === store.selectedId));
  const preview = useClipboardStore((store) => store.preview);
  const isRevealed = useClipboardStore((store) => store.isRevealed);
  return (
    <aside aria-label="미리보기" className="overflow-y-auto border-l border-line">
      {item && (
        // A new item starts at the top again.
        <div key={item.id} className="space-y-3 p-4">
          <p className="flex gap-2 text-muted">
            <span className="shrink-0 font-semibold text-ink">{TYPES[item.content_type].name}</span>
            <span className="min-w-0 grow truncate">{item.source_app_name}</span>
            <time className="shrink-0">{timeAgo(item.last_used_at)}</time>
          </p>
          {preview?.is_sensitive && (
            <p className="rounded border border-line bg-card p-2">
              {isRevealed
                ? "원문을 보고 있습니다. Ctrl+R로 다시 가릴 수 있습니다."
                : "가려진 부분이 있습니다. Ctrl+R로 볼 수 있습니다."}
            </p>
          )}
          {preview?.image_path && (
            <img src={preview.image_path} alt={item.preview_snippet} className="max-h-64 max-w-full rounded-sm" />
          )}
          {preview && preview.raw_text !== null && <TextPreview preview={preview} />}
        </div>
      )}
    </aside>
  );
}
