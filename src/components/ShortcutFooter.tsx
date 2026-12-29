import type { ReactNode } from "react";
import { Settings } from "lucide-react";
import { useClipboardStore } from "../store/useClipboardStore";

function Hint({ keys, children }: { keys: string; children: ReactNode }) {
  return (
    <span className="whitespace-nowrap">
      <kbd className="text-ink">{keys}</kbd> {children}
    </span>
  );
}

const button = "shrink-0 rounded px-1.5 py-0.5 whitespace-nowrap hover:bg-card hover:text-ink";

/** The bottom row: news when there is some, otherwise the most important keys. */
export function ShortcutFooter() {
  const message = useClipboardStore((store) => store.message);
  const isPaused = useClipboardStore((store) => store.isPaused);
  const isCompact = useClipboardStore((store) => store.isCompact);
  const isFiltered = useClipboardStore((store) => store.query !== "" || store.filter !== "all");
  const togglePause = useClipboardStore((store) => store.togglePause);
  const togglePalette = useClipboardStore((store) => store.togglePalette);
  const openSettings = useClipboardStore((store) => store.openSettings);
  // There is not enough room for everything beside the list alone.
  const showsHints = !message && !(isCompact && isPaused);
  return (
    <footer data-grip className="flex items-center gap-4 border-t border-line px-4 text-xs text-muted">
      {message && (
        <p
          role={message.kind === "error" ? "alert" : "status"}
          title={message.text}
          className={`min-w-0 truncate ${message.kind === "error" ? "text-removed-ink" : "text-ink"}`}
        >
          {message.text}
        </p>
      )}
      {showsHints && (
        <>
          <Hint keys="Enter">붙여넣기</Hint>
          <Hint keys="Shift+Enter">정제</Hint>
          {!isCompact && <Hint keys="Esc">{isFiltered ? "전체 목록" : "닫기"}</Hint>}
        </>
      )}
      <span className="ml-auto flex shrink-0 items-center gap-2">
        {isPaused && (
          <>
            <span className="font-semibold text-ink">일시정지 중</span>
            <button type="button" tabIndex={-1} onClick={togglePause} className={`${button} underline`}>
              다시 시작
            </button>
          </>
        )}
        <button
          type="button"
          tabIndex={-1}
          aria-label="설정"
          title="설정 (Ctrl+,)"
          onClick={openSettings}
          className={button}
        >
          <Settings aria-hidden size={14} />
        </button>
        <button type="button" tabIndex={-1} onClick={togglePalette} className={button}>
          <Hint keys="Tab">작업</Hint>
        </button>
      </span>
    </footer>
  );
}
