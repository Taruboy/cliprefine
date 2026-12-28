import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ClipboardItemDto, ContentType } from "./types/ipc";

const TYPE_NAMES: Record<ContentType, string> = {
  plain_text: "텍스트",
  rich_text: "서식",
  url: "URL",
  code_json: "JSON",
  color: "색상",
  timestamp: "시각",
  image: "이미지",
};

// A plain list for checking what is captured. M5 replaces it.
export default function App() {
  const [items, setItems] = useState<ClipboardItemDto[]>([]);
  const [error, setError] = useState("");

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
          <li key={item.id} className="flex gap-4 py-2">
            <span className="w-14 shrink-0 text-gray-600">{TYPE_NAMES[item.content_type]}</span>
            <span className="min-w-0 grow truncate">{item.preview_snippet}</span>
            <span className="shrink-0 text-gray-600">{item.source_app_name}</span>
          </li>
        ))}
      </ul>
    </main>
  );
}
