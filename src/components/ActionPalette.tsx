import { useEffect, useRef } from "react";
import { paletteEntries, useClipboardStore } from "../store/useClipboardStore";

/** Everything that can be done with the chosen item, so that no shortcut has to be learned. */
export function ActionPalette() {
  const store = useClipboardStore();
  const listRef = useRef<HTMLUListElement>(null);
  const { paletteIndex } = store;
  const entries = paletteEntries(store);

  useEffect(() => {
    listRef.current?.children[paletteIndex ?? 0]?.scrollIntoView({ block: "nearest" });
  }, [paletteIndex, entries.length]);

  if (entries.length === 0) return null;
  return (
    <ul
      ref={listRef}
      id="palette"
      role="listbox"
      aria-label="작업"
      className="absolute right-2 bottom-10 max-h-[calc(100%-7rem)] w-72 overflow-y-auto rounded-md border border-line bg-card py-1 shadow-lg shadow-black/20"
    >
      {entries.map(({ id, label, keys }, index) => (
        <li
          key={id}
          id={`palette-${id}`}
          role="option"
          aria-selected={index === paletteIndex}
          onClick={() => store.runPalette(index)}
          className={`flex justify-between gap-4 px-3 py-1.5 ${
            index === paletteIndex ? "bg-ink text-ground" : "hover:bg-ground"
          }`}
        >
          <span>{label}</span>
          {keys && <kbd className="font-normal opacity-75">{keys}</kbd>}
        </li>
      ))}
    </ul>
  );
}
