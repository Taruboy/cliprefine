import type { DiffSegment } from "../types/ipc";

// Thousands of coloured pieces would make every move in the list slow.
const MAX_SEGMENTS = 500;
const CONTEXT = 30;
const LONG = new RegExp(`^([^]{${CONTEXT}})[^]{20,}([^]{${CONTEXT}})$`, "u");

/** Keeps only the text next to a change, so that the changes are visible without scrolling. */
function shorten(text: string, isFirst: boolean, isLast: boolean) {
  const [, start, end] = LONG.exec(text) ?? [];
  if (start === undefined) return text;
  return `${isFirst ? "" : start}…${isLast ? "" : end}`;
}

/** What the default refinement removes and adds. */
export function DiffViewer({ segments }: { segments: DiffSegment[] }) {
  return (
    <>
      {segments.slice(0, MAX_SEGMENTS).map(({ kind, text }, index) => {
        if (kind === "delete") {
          return (
            <del key={index} className="rounded-xs bg-removed text-removed-ink">
              {text.replace(/\r?\n/g, "↵")}
            </del>
          );
        }
        if (kind === "insert") {
          return (
            <ins key={index} className="rounded-xs bg-added text-added-ink no-underline">
              {text.replace(/\r?\n/g, "↵\n")}
            </ins>
          );
        }
        return <span key={index}>{shorten(text, index === 0, index === segments.length - 1)}</span>;
      })}
      {segments.length > MAX_SEGMENTS && "…"}
    </>
  );
}
