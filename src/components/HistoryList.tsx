import { useEffect, useRef, type UIEvent } from "react";
import { useClipboardStore } from "../store/useClipboardStore";
import { HistoryItemCard } from "./HistoryItemCard";

export function HistoryList() {
  const items = useClipboardStore((store) => store.items);
  const selectedId = useClipboardStore((store) => store.selectedId);
  const showsNumbers = useClipboardStore((store) => store.showsNumbers);
  const isLoaded = useClipboardStore((store) => store.isLoaded);
  const isFiltered = useClipboardStore((store) => store.query !== "" || store.filter !== "all");
  const loadMore = useClipboardStore((store) => store.loadMore);
  const listRef = useRef<HTMLUListElement>(null);
  const selectedIndex = items.findIndex((item) => item.id === selectedId);

  useEffect(() => {
    // The numbers belong to the first rows, so those must be visible.
    if (showsNumbers) listRef.current?.scrollTo(0, 0);
    else listRef.current?.children[selectedIndex]?.scrollIntoView({ block: "nearest" });
  }, [selectedId, selectedIndex, showsNumbers]);

  function onScroll({ currentTarget: list }: UIEvent<HTMLUListElement>) {
    if (list.scrollTop + 2 * list.clientHeight >= list.scrollHeight) loadMore();
  }

  if (isLoaded && items.length === 0) {
    return (
      <p className="self-center px-8 text-center text-muted">
        {isFiltered
          ? "맞는 항목이 없습니다. Esc를 누르면 전체 목록으로 돌아갑니다."
          : "아직 복사한 내용이 없습니다. 아무 글이나 복사해 보세요."}
      </p>
    );
  }
  return (
    <ul ref={listRef} id="history" role="listbox" aria-label="복사 기록" onScroll={onScroll} className="overflow-y-auto">
      {items.map((item, index) => (
        <HistoryItemCard
          key={item.id}
          item={item}
          isSelected={item.id === selectedId}
          number={showsNumbers && index < 9 ? index + 1 : null}
        />
      ))}
    </ul>
  );
}
