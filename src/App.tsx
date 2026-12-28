import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ClipboardItemDto, ContentType, DiffSegment, ItemPreviewDto } from "./types/ipc";

const TYPE_NAMES: Record<ContentType, string> = {
  plain_text: "텍스트",
  rich_text: "서식",
  url: "URL",
  code_json: "JSON",
  color: "색상",
  timestamp: "시각",
  image: "이미지",
};

const DIFF_STYLES: Record<DiffSegment["kind"], string> = {
  equal: "",
  delete: "bg-red-100 text-red-900 line-through",
  insert: "bg-green-100 text-green-900 no-underline",
};

// Drawing megabytes of text would freeze the window.
const MAX_SHOWN = 20_000;

function changeNote({ default_refined_text, diff_segments }: ItemPreviewDto) {
  if (default_refined_text === null) return "정제할 내용이 없습니다.";
  if (diff_segments.length === 0) return "글이 길어 바뀐 부분을 표시하지 않습니다.";
  if (diff_segments.every((segment) => segment.kind === "equal")) return "글자는 그대로이고 서식만 지웁니다.";
  return "";
}

function Preview({ preview }: { preview: ItemPreviewDto }) {
  const box = "max-h-64 overflow-auto whitespace-pre-wrap break-words rounded bg-gray-50 p-3";
  const note = changeNote(preview);
  const result = preview.default_refined_text ?? preview.raw_text ?? "";
  return (
    <div className="space-y-2 pb-4">
      {note && <p>{note}</p>}
      {!note && (
        <>
          <h2 className="font-semibold">바뀌는 부분</h2>
          <p className={box}>
            {preview.diff_segments.map(({ kind, text }, index) => {
              const Tag = kind === "delete" ? "del" : kind === "insert" ? "ins" : "span";
              return (
                <Tag key={index} className={DIFF_STYLES[kind]}>
                  {text}
                </Tag>
              );
            })}
          </p>
        </>
      )}
      {result && (
        <>
          <h2 className="font-semibold">{preview.default_refined_text === null ? "원본" : "정제 결과"}</h2>
          <p className={box}>{result.slice(0, MAX_SHOWN)}</p>
        </>
      )}
      {preview.actions.length > 0 && (
        <p className="text-gray-600">
          쓸 수 있는 정제: {preview.actions.map(({ label, is_default }) => (is_default ? `${label}(기본)` : label)).join(", ")}
        </p>
      )}
    </div>
  );
}

// A plain list for checking what is captured and refined. M5 replaces it.
export default function App() {
  const [items, setItems] = useState<ClipboardItemDto[]>([]);
  const [error, setError] = useState("");
  const [preview, setPreview] = useState<ItemPreviewDto | null>(null);
  const previewRequest = useRef(0);

  async function togglePreview(id: number) {
    const request = ++previewRequest.current;
    setPreview(null);
    if (preview?.id === id) return;
    try {
      const found = await invoke<ItemPreviewDto>("get_item_preview", { id, reveal: false });
      if (request !== previewRequest.current) return;
      setPreview(found);
      setError("");
    } catch (e) {
      if (request === previewRequest.current) setError(String(e));
    }
  }

  useEffect(() => {
    let latest = 0;
    async function load() {
      const request = ++latest;
      try {
        const args = { text: "", filter: "all", limit: 50, offset: 0 };
        const found = await invoke<ClipboardItemDto[]>("query_history", args);
        if (request !== latest) return;
        setItems(found);
        setError("");
      } catch (e) {
        if (request === latest) setError(String(e));
      }
    }
    const listening = listen("clipboard:updated", load);
    // Loading after the listener is ready means no copy can fall in between.
    listening.then(load, (e) => setError(String(e)));
    return () => {
      latest = -1;
      listening.then((stop) => stop(), () => {});
    };
  }, []);

  return (
    <main className="p-6">
      <h1 className="text-xl font-semibold">ClipRefine</h1>
      {error && (
        <p role="alert" className="mt-4 text-red-700">
          기록을 불러오지 못했습니다. {error}
        </p>
      )}
      {items.length === 0 && !error && (
        <p className="mt-4">아직 복사한 내용이 없습니다. 아무 글이나 복사해 보세요.</p>
      )}
      <ul className="mt-4 divide-y divide-gray-200">
        {items.map((item) => (
          <li key={item.id}>
            <button
              type="button"
              aria-expanded={preview?.id === item.id}
              onClick={() => togglePreview(item.id)}
              className="flex w-full gap-4 py-2 text-left"
            >
              <span className="w-14 shrink-0 text-gray-600">{TYPE_NAMES[item.content_type]}</span>
              <span className="min-w-0 grow truncate">{item.preview_snippet}</span>
              {item.has_refinement && <span className="shrink-0 text-green-800">정제 가능</span>}
              <span className="shrink-0 text-gray-600">{item.source_app_name}</span>
            </button>
            {preview?.id === item.id && <Preview preview={preview} />}
          </li>
        ))}
      </ul>
    </main>
  );
}
