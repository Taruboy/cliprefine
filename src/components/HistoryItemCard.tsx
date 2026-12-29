import { memo } from "react";
import {
  ALargeSmall,
  Braces,
  Clock,
  Image,
  Link,
  Lock,
  Palette,
  Pilcrow,
  Pin,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import { useClipboardStore } from "../store/useClipboardStore";
import type { ClipboardItemDto, ContentType } from "../types/ipc";

export const TYPES: Record<ContentType, { name: string; icon: LucideIcon }> = {
  plain_text: { name: "텍스트", icon: Pilcrow },
  rich_text: { name: "서식 있는 텍스트", icon: ALargeSmall },
  url: { name: "URL", icon: Link },
  code_json: { name: "코드/JSON", icon: Braces },
  color: { name: "색상", icon: Palette },
  timestamp: { name: "시각", icon: Clock },
  image: { name: "이미지", icon: Image },
};

function TypeMark({ item }: { item: ClipboardItemDto }) {
  const { name, icon: Icon } = TYPES[item.content_type];
  if (item.thumb_path) {
    return <img src={item.thumb_path} alt={name} loading="lazy" className="size-7 rounded-sm object-cover" />;
  }
  if (item.content_type === "color") {
    const color = { background: item.preview_snippet };
    return <span role="img" aria-label={name} style={color} className="size-5 rounded-sm border border-line" />;
  }
  return <Icon role="img" aria-label={name} size={16} className="text-muted" />;
}

interface Props {
  item: ClipboardItemDto;
  isSelected: boolean;
  // Shown while Alt is held.
  number: number | null;
}

export const HistoryItemCard = memo(function HistoryItemCard({ item, isSelected, number }: Props) {
  const select = useClipboardStore((store) => store.select);
  const paste = useClipboardStore((store) => store.paste);
  // A bar as well, because the two backgrounds are hard to tell apart.
  const look = isSelected ? "border-line border-l-ink bg-card" : "border-transparent";
  return (
    <li
      id={`item-${item.id}`}
      role="option"
      aria-selected={isSelected}
      onClick={() => select(item.id)}
      onDoubleClick={() => paste({ type: "Raw" }, item.id)}
      className={`flex h-[38px] items-center gap-2.5 border-y border-l-[3px] pr-3 pl-2.5 ${look}`}
    >
      <span className="flex w-7 shrink-0 items-center justify-center">
        {number === null ? (
          <TypeMark item={item} />
        ) : (
          <kbd className="size-6 rounded bg-ink text-center leading-6 text-ground">{number}</kbd>
        )}
      </span>
      <span className="min-w-0 grow truncate">{item.preview_snippet}</span>
      <span className="flex shrink-0 items-center gap-1.5 text-muted">
        {item.is_sensitive && <Lock role="img" aria-label="민감한 내용" size={14} />}
        {item.has_refinement && <Sparkles role="img" aria-label="정제 가능" size={14} className="text-added-ink" />}
        {item.is_pinned && <Pin role="img" aria-label="고정됨" size={14} className="fill-current text-ink" />}
      </span>
    </li>
  );
});
