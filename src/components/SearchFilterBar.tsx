import type { RefObject } from "react";
import { Search } from "lucide-react";
import { FILTERS } from "../hooks/useKeyboardNav";
import { paletteEntries, useClipboardStore } from "../store/useClipboardStore";
import type { Filter } from "../types/ipc";

const FILTER_NAMES: Record<Filter, string> = {
  all: "전체",
  url: "URL",
  code_json: "코드/JSON",
  color: "색상",
  image: "이미지",
  pinned: "고정",
};

/** The two top rows of the window. */
export function SearchFilterBar({ inputRef }: { inputRef: RefObject<HTMLInputElement | null> }) {
  const query = useClipboardStore((store) => store.query);
  const filter = useClipboardStore((store) => store.filter);
  const setQuery = useClipboardStore((store) => store.setQuery);
  const setFilter = useClipboardStore((store) => store.setFilter);
  const isPaletteOpen = useClipboardStore((store) => store.paletteIndex !== null);
  const activeId = useClipboardStore((store) => {
    if (store.paletteIndex === null) return store.selectedId === null ? undefined : `item-${store.selectedId}`;
    const entry = paletteEntries(store)[store.paletteIndex];
    return entry && `palette-${entry.id}`;
  });
  return (
    <>
      <div data-grip className="flex items-center gap-2.5 px-4">
        <Search aria-hidden size={17} className="shrink-0 text-muted" />
        <input
          ref={inputRef}
          autoFocus
          role="combobox"
          aria-label="기록 검색"
          aria-expanded
          aria-autocomplete="list"
          aria-controls={isPaletteOpen ? "palette" : "history"}
          aria-activedescendant={activeId}
          autoComplete="off"
          spellCheck={false}
          placeholder="복사한 내용 검색"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          className="h-full min-w-0 grow bg-transparent text-[15px] outline-none select-text placeholder:text-muted"
        />
      </div>
      <div
        data-grip
        role="group"
        aria-label="종류"
        className="flex items-center gap-1 border-b border-line px-3 pb-1.5"
      >
        {FILTERS.map((name, index) => (
          <button
            key={name}
            type="button"
            tabIndex={-1}
            title={`Ctrl+${index + 1}`}
            aria-pressed={name === filter}
            onClick={() => setFilter(name)}
            className={`rounded px-2 py-1 whitespace-nowrap ${
              name === filter ? "bg-ink font-semibold text-ground" : "text-muted hover:text-ink"
            }`}
          >
            {FILTER_NAMES[name]}
          </button>
        ))}
      </div>
    </>
  );
}
