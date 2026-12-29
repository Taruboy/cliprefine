import { useRef, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ActionPalette } from "./components/ActionPalette";
import { HistoryList } from "./components/HistoryList";
import { PreviewInspector } from "./components/PreviewInspector";
import { SearchFilterBar } from "./components/SearchFilterBar";
import { SettingsView } from "./components/SettingsView";
import { ShortcutFooter } from "./components/ShortcutFooter";
import { useKeyboardNav } from "./hooks/useKeyboardNav";
import { useTauriEvents } from "./hooks/useTauriEvents";
import { useClipboardStore } from "./store/useClipboardStore";

export default function App() {
  const isSettingsOpen = useClipboardStore((store) => store.isSettingsOpen);
  useTauriEvents();

  // The browser's own menu would offer to reload and to print.
  function onContextMenu(event: MouseEvent) {
    if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
  }

  // The free parts of the bars move the window, and a double click there puts it back.
  function onMouseDown(event: MouseEvent) {
    const { button, detail, target } = event;
    if (button !== 0 || !(target instanceof Element)) return;
    if (!target.closest("[data-grip]") || target.closest("button, input")) return;
    event.preventDefault();
    invoke(detail === 2 ? "reset_position" : "start_drag").catch(console.error);
  }

  return (
    <div className="contents" onContextMenu={onContextMenu} onMouseDown={onMouseDown}>
      {isSettingsOpen ? <SettingsView /> : <Popup />}
    </div>
  );
}

function Popup() {
  const inputRef = useRef<HTMLInputElement>(null);
  const isCompact = useClipboardStore((store) => store.isCompact);
  const isPaletteOpen = useClipboardStore((store) => store.paletteIndex !== null);
  useKeyboardNav(inputRef);

  // The search box keeps the focus. Only the preview's text can be selected with the mouse.
  function onMouseDown(event: MouseEvent) {
    const isSelectable = event.target instanceof Element && event.target.closest("[data-selectable]");
    if (event.target !== inputRef.current && !isSelectable) event.preventDefault();
  }

  function onMouseUp() {
    if (!getSelection()?.toString()) inputRef.current?.focus();
  }

  return (
    <main
      className="relative grid h-screen grid-rows-[48px_36px_minmax(0,1fr)_34px]"
      onMouseDown={onMouseDown}
      onMouseUp={onMouseUp}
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
