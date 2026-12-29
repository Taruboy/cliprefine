import { useRef, type MouseEvent } from "react";
import { ActionPalette } from "./components/ActionPalette";
import { HistoryList } from "./components/HistoryList";
import { PreviewInspector } from "./components/PreviewInspector";
import { SearchFilterBar } from "./components/SearchFilterBar";
import { ShortcutFooter } from "./components/ShortcutFooter";
import { useKeyboardNav } from "./hooks/useKeyboardNav";
import { useTauriEvents } from "./hooks/useTauriEvents";
import { useClipboardStore } from "./store/useClipboardStore";

export default function App() {
  const inputRef = useRef<HTMLInputElement>(null);
  const isCompact = useClipboardStore((store) => store.isCompact);
  const isPaletteOpen = useClipboardStore((store) => store.paletteIndex !== null);
  useKeyboardNav(inputRef);
  useTauriEvents();

  const isInput = (event: MouseEvent) => event.target === inputRef.current;

  // The search box keeps the focus. Only the preview's text can be selected with the mouse.
  function onMouseDown(event: MouseEvent) {
    const isSelectable = event.target instanceof Element && event.target.closest("[data-selectable]");
    if (!isInput(event) && !isSelectable) event.preventDefault();
  }

  function onMouseUp() {
    if (!getSelection()?.toString()) inputRef.current?.focus();
  }

  // The browser's own menu would offer to reload and to print.
  function onContextMenu(event: MouseEvent) {
    if (!isInput(event)) event.preventDefault();
  }

  return (
    <main
      className="relative grid h-screen grid-rows-[48px_36px_minmax(0,1fr)_34px]"
      onMouseDown={onMouseDown}
      onMouseUp={onMouseUp}
      onContextMenu={onContextMenu}
    >
      <SearchFilterBar inputRef={inputRef} />
      <div className={`grid min-h-0 ${isCompact ? "grid-cols-1" : "grid-cols-[minmax(0,1fr)_300px]"}`}>
        <HistoryList />
        {!isCompact && <PreviewInspector />}
      </div>
      <ShortcutFooter />
      {isPaletteOpen && <ActionPalette />}
    </main>
  );
}
