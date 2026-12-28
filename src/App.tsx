import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  ClipboardItemDto,
  ContentType,
  DiffSegment,
  ItemPreviewDto,
  PasteMode,
  PasteOutcome,
} from "./types/ipc";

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
    </div>
  );
}

const MODES: { label: string; keys: string; mode: PasteMode }[] = [
  { label: "원본", keys: "Enter", mode: { type: "Raw" } },
  { label: "정제", keys: "Shift+Enter", mode: { type: "SmartDefault" } },
  { label: "텍스트만", keys: "Ctrl+Enter", mode: { type: "PlainText" } },
  { label: "복사만", keys: "Ctrl+C", mode: { type: "CopyOnly" } },
];

// A plain list for checking what is captured, refined and pasted. M5 replaces it.
export default function App() {
  const [items, setItems] = useState<ClipboardItemDto[]>([]);
  const [chosenId, setChosenId] = useState<number | null>(null);
  const [preview, setPreview] = useState<ItemPreviewDto | null>(null);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const isPasting = useRef(false);
  const chosen = items.find((item) => item.id === chosenId) ?? items[0];
  const shownPreview = preview?.id === chosen?.id ? preview : null;

  useEffect(() => {
    let latest = 0;
    async function load() {
      const request = ++latest;
      try {
        const args = { text: "", filter: "all", limit: 50, offset: 0 };
        const found = await invoke<ClipboardItemDto[]>("query_history", args);
        if (request !== latest) return;
        setItems(found);
        // Kept from here on, so that a new copy cannot replace the choice just before Enter.
        setChosenId((id) => id ?? found[0]?.id ?? null);
      } catch (e) {
        if (request === latest) setError(`기록을 불러오지 못했습니다. ${e}`);
      }
    }
    function startOver() {
      // A button that was used last time would otherwise take the next Enter.
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
      setChosenId(null);
      setError("");
      setStatus("");
      window.scrollTo(0, 0);
      load();
    }
    const listening = Promise.all([listen("clipboard:updated", load), listen("popup:shown", startOver)]);
    // Loading after the listeners are ready means no copy can fall in between.
    listening.then(load, (e) => setError(String(e)));
    return () => {
      latest = -1;
      listening.then((stops) => stops.forEach((stop) => stop()), () => {});
    };
  }, []);

  useEffect(() => {
    if (chosen === undefined) return;
    let isCurrent = true;
    document.getElementById(`item-${chosen.id}`)?.scrollIntoView({ block: "nearest" });
    invoke<ItemPreviewDto>("get_item_preview", { id: chosen.id, reveal: false }).then(
      (found) => isCurrent && setPreview(found),
      (e) => isCurrent && setError(`미리보기를 만들지 못했습니다. ${e}`),
    );
    return () => {
      isCurrent = false;
    };
  }, [chosen?.id]);

  async function paste(mode: PasteMode) {
    if (chosen === undefined || isPasting.current) return;
    isPasting.current = true;
    setError("");
    setStatus("");
    try {
      const outcome = await invoke<PasteOutcome>("execute_paste", { id: chosen.id, mode });
      if (outcome === "copied") setStatus("복사했습니다. 붙여넣을 곳에서 Ctrl+V를 누르세요.");
    } catch (e) {
      setError(String(e));
    } finally {
      isPasting.current = false;
    }
  }

  function move(step: number) {
    const next = items[items.indexOf(chosen) + step];
    if (next) setChosenId(next.id);
  }

  function onKeyDown(event: KeyboardEvent) {
    const isOnAction = event.target instanceof Element && event.target.closest("[data-actions]") !== null;
    if (event.key === "ArrowDown") move(1);
    else if (event.key === "ArrowUp") move(-1);
    else if (event.key === "Escape") invoke("hide_popup").catch((e) => setError(String(e)));
    else if (event.key === "Enter" && !isOnAction) {
      // A held key repeats, but one press pastes once.
      if (!event.repeat) paste({ type: event.shiftKey ? "SmartDefault" : event.ctrlKey ? "PlainText" : "Raw" });
    } else if (event.ctrlKey && event.code === "KeyC" && !getSelection()?.toString()) {
      if (!event.repeat) paste({ type: "CopyOnly" });
    } else return;
    event.preventDefault();
  }

  // Renewed after every render, so that it always sees the current choice.
  useEffect(() => {
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  const button = "rounded border border-gray-400 px-2 py-1 hover:bg-gray-100";
  return (
    <main className="p-4">
      {error && (
        <p role="alert" className="sticky top-0 mb-2 bg-red-50 p-2 text-red-800">
          {error}
        </p>
      )}
      {status && (
        <p role="status" className="sticky top-0 mb-2 bg-green-50 p-2 text-green-900">
          {status}
        </p>
      )}
      {items.length === 0 && !error && <p>아직 복사한 내용이 없습니다. 아무 글이나 복사해 보세요.</p>}
      <ul className="divide-y divide-gray-200">
        {items.map((item) => (
          <li key={item.id} id={`item-${item.id}`}>
            <button
              type="button"
              aria-current={item === chosen}
              onClick={() => setChosenId(item.id)}
              className={`flex w-full gap-4 p-2 text-left ${item === chosen ? "bg-blue-100" : ""}`}
            >
              <span className="w-14 shrink-0 text-gray-600">{TYPE_NAMES[item.content_type]}</span>
              <span className="min-w-0 grow truncate">{item.preview_snippet}</span>
              {item.has_refinement && <span className="shrink-0 text-green-800">정제 가능</span>}
              <span className="shrink-0 text-gray-600">{item.source_app_name}</span>
            </button>
            {item === chosen && (
              <div className="p-2">
                <div data-actions className="mb-2 flex flex-wrap gap-2">
                  {MODES.map(({ label, keys, mode }) => (
                    <button key={label} type="button" title={keys} onClick={() => paste(mode)} className={button}>
                      {label}
                    </button>
                  ))}
                  {shownPreview?.actions.map(({ id, label }) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => paste({ type: "Action", action_id: id })}
                      className={`${button} text-green-900`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                {shownPreview && <Preview preview={shownPreview} />}
              </div>
            )}
          </li>
        ))}
      </ul>
    </main>
  );
}
