import { act, useRef } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useClipboardStore } from "../store/useClipboardStore";
import { useKeyboardNav } from "./useKeyboardNav";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const names = [
  "move",
  "paste",
  "setFilter",
  "togglePin",
  "remove",
  "toggleReveal",
  "toggleCompact",
  "togglePalette",
  "runPalette",
  "openSettings",
  "escape",
] as const;

const original = useClipboardStore.getState();
let done: unknown[][] = [];
let root: Root;
let input: HTMLInputElement;

function Search() {
  const ref = useRef<HTMLInputElement>(null);
  useKeyboardNav(ref);
  return (
    <>
      <input ref={ref} />
      <button type="button" />
    </>
  );
}

function press(init: KeyboardEventInit, type = "keydown") {
  const event = new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init });
  (document.activeElement ?? document.body).dispatchEvent(event);
  return event;
}

beforeEach(() => {
  done = [];
  const spies = names.map((name) => [name, vi.fn((...args: unknown[]) => void done.push([name, ...args]))]);
  useClipboardStore.setState({ ...original, ...Object.fromEntries(spies) });
  const container = document.body.appendChild(document.createElement("div"));
  root = createRoot(container);
  act(() => root.render(<Search />));
  input = document.querySelector("input")!;
  input.focus();
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
});

const ctrl = { ctrlKey: true };
const shortcuts: [KeyboardEventInit, unknown[]][] = [
  [{ key: "ArrowDown", code: "ArrowDown" }, ["move", 1]],
  [{ key: "ArrowUp", code: "ArrowUp" }, ["move", -1]],
  [{ key: "n", code: "KeyN", ...ctrl }, ["move", 1]],
  [{ key: "p", code: "KeyP", ...ctrl }, ["move", -1]],
  [{ key: "Enter", code: "Enter" }, ["paste", { type: "Raw" }]],
  [{ key: "Enter", code: "NumpadEnter" }, ["paste", { type: "Raw" }]],
  [{ key: "Enter", code: "Enter", shiftKey: true }, ["paste", { type: "SmartDefault" }]],
  [{ key: "Enter", code: "Enter", ...ctrl }, ["paste", { type: "PlainText" }]],
  [{ key: "c", code: "KeyC", ...ctrl }, ["paste", { type: "CopyOnly" }]],
  [{ key: "ㅊ", code: "KeyC", ...ctrl }, ["paste", { type: "CopyOnly" }]],
  [{ key: "1", code: "Digit1", altKey: true }, ["paste", { type: "Raw" }, 0]],
  [{ key: "9", code: "Digit9", altKey: true }, ["paste", { type: "Raw" }, 8]],
  [{ key: "1", code: "Digit1", ...ctrl }, ["setFilter", "all"]],
  [{ key: "2", code: "Digit2", ...ctrl }, ["setFilter", "url"]],
  [{ key: "3", code: "Digit3", ...ctrl }, ["setFilter", "code_json"]],
  [{ key: "4", code: "Digit4", ...ctrl }, ["setFilter", "color"]],
  [{ key: "5", code: "Digit5", ...ctrl }, ["setFilter", "image"]],
  [{ key: "6", code: "Digit6", ...ctrl }, ["setFilter", "pinned"]],
  [{ key: "Tab", code: "Tab" }, ["togglePalette"]],
  [{ key: "k", code: "KeyK", ...ctrl }, ["togglePalette"]],
  [{ key: "\\", code: "Backslash", ...ctrl }, ["toggleCompact"]],
  [{ key: "d", code: "KeyD", ...ctrl }, ["togglePin"]],
  [{ key: "r", code: "KeyR", ...ctrl }, ["toggleReveal"]],
  [{ key: ",", code: "Comma", ...ctrl }, ["openSettings"]],
  [{ key: "Delete", code: "Delete" }, ["remove"]],
  [{ key: "Escape", code: "Escape" }, ["escape"]],
];

test.each(shortcuts)("%o does %o", (init, expected) => {
  const event = press(init);
  expect(done).toEqual([expected]);
  expect(event.defaultPrevented).toBe(true);
});

test("Enter runs the chosen action while the palette is open", () => {
  useClipboardStore.setState({ paletteIndex: 0 });
  press({ key: "Enter", code: "Enter" });
  expect(done).toEqual([["runPalette"]]);
});

test("keys that belong to a Korean syllable are left alone", () => {
  press({ key: "ArrowDown", code: "ArrowDown", isComposing: true });
  press({ key: "Enter", code: "Enter", isComposing: true });
  press({ key: "Process", code: "Enter" });
  expect(done).toEqual([]);
});

test("a held key only goes on moving", () => {
  press({ key: "ArrowDown", code: "ArrowDown", repeat: true });
  press({ key: "n", code: "KeyN", ctrlKey: true, repeat: true });
  expect(done).toEqual([
    ["move", 1],
    ["move", 1],
  ]);
  done = [];
  for (const init of [
    { key: "Enter", code: "Enter" },
    { key: "Delete", code: "Delete" },
    { key: "Escape", code: "Escape" },
    { key: "d", code: "KeyD", ctrlKey: true },
    { key: "1", code: "Digit1", altKey: true },
  ]) {
    expect(press({ ...init, repeat: true }).defaultPrevented).toBe(true);
  }
  expect(done).toEqual([]);
});

test("Delete edits the search text before it deletes an item", () => {
  input.value = "ab";
  input.setSelectionRange(0, 0);
  expect(press({ key: "Delete", code: "Delete" }).defaultPrevented).toBe(false);
  input.setSelectionRange(0, 2);
  expect(press({ key: "Delete", code: "Delete" }).defaultPrevented).toBe(false);
  expect(done).toEqual([]);
  input.setSelectionRange(2, 2);
  expect(press({ key: "Delete", code: "Delete" }).defaultPrevented).toBe(true);
  expect(done).toEqual([["remove"]]);
});

test("Ctrl+C copies selected search text", () => {
  input.value = "ab";
  input.setSelectionRange(0, 1);
  expect(press({ key: "c", code: "KeyC", ctrlKey: true }).defaultPrevented).toBe(false);
  expect(done).toEqual([]);
});

test("Alt shows the numbers while it is held", () => {
  const shown = () => useClipboardStore.getState().showsNumbers;
  expect(press({ key: "Alt", code: "AltLeft", altKey: true }).defaultPrevented).toBe(true);
  expect(shown()).toBe(true);
  expect(press({ key: "Alt", code: "AltLeft" }, "keyup").defaultPrevented).toBe(true);
  expect(shown()).toBe(false);
  press({ key: "Alt", code: "AltLeft", altKey: true });
  window.dispatchEvent(new Event("blur"));
  expect(shown()).toBe(false);
});

test("other combinations are not shortcuts", () => {
  for (const extra of [{ altKey: true }, { shiftKey: true }, { metaKey: true }]) {
    expect(press({ key: "c", code: "KeyC", ctrlKey: true, ...extra }).defaultPrevented).toBe(false);
  }
  expect(done).toEqual([]);
});

test("typing always reaches the search box", () => {
  document.querySelector("button")!.focus();
  press({ key: "Shift", code: "ShiftLeft", shiftKey: true });
  expect(document.activeElement).not.toBe(input);
  press({ key: "a", code: "KeyA" });
  expect(document.activeElement).toBe(input);
});
