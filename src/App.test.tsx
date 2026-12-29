import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test } from "vitest";
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import App from "./App";
import type { ClipboardItemDto, ItemPreviewDto } from "./types/ipc";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let history: ClipboardItemDto[] = [];
let previews: Record<number, Partial<ItemPreviewDto>> = {};
let pasted: unknown[] = [];
let secrets: unknown[] = [];
let searches = 0;
let commands: string[] = [];
let isCompact = false;
let root: Root;

function item(id: number, snippet: string, more: Partial<ClipboardItemDto> = {}): ClipboardItemDto {
  return {
    id,
    content_type: "plain_text",
    preview_snippet: snippet,
    thumb_path: null,
    metadata_json: "{}",
    has_refinement: false,
    is_sensitive: false,
    source_app_name: "Chrome",
    source_app_exe: "chrome.exe",
    is_pinned: false,
    last_used_at: Date.now(),
    ...more,
  };
}

function answer(command: string, args: Record<string, unknown>) {
  commands.push(command);
  switch (command) {
    case "get_compact":
      return isCompact;
    case "get_settings":
      return {
        shortcut: "Alt+V",
        theme: "system",
        max_items: 1000,
        retention_days: 30,
        paste_delay_ms: 40,
        autostart: false,
        excluded_apps: [],
      };
    case "list_source_apps":
      return [];
    case "query_history":
      searches += 1;
      return history.filter((entry) => entry.preview_snippet.includes(args.text as string));
    case "get_item_preview":
      return {
        id: args.id,
        content_type: "plain_text",
        raw_text: "글",
        image_path: null,
        default_refined_text: null,
        diff_segments: [],
        actions: [],
        is_sensitive: false,
        ...previews[args.id as number],
      };
    case "copy_secret":
      secrets.push(args.text);
      return null;
    case "execute_paste":
      pasted.push(args);
      return "pasted";
  }
}

const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 5)));
const input = () => document.querySelector("input")!;
const shown = () => document.body.textContent ?? "";

async function open() {
  await act(() => emit("popup:shown"));
  await settle();
}

async function type(text: string) {
  // React only notices a value that was set behind its back.
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input(), text);
  act(() => void input().dispatchEvent(new Event("input", { bubbles: true })));
  await settle();
}

async function press(init: KeyboardEventInit) {
  act(() => void input().dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init })));
  await settle();
}

async function start() {
  root = createRoot(document.body.appendChild(document.createElement("div")));
  act(() => root.render(<App />));
  await settle();
}

beforeEach(async () => {
  [history, previews, pasted, secrets, commands] = [[], {}, [], [], []];
  isCompact = false;
  mockIPC((command, args) => answer(command, args as Record<string, unknown>), { shouldMockEvents: true });
  await start();
});

afterEach(async () => {
  act(() => root.unmount());
  await settle();
  clearMocks();
  document.body.replaceChildren();
});

test("the whole flow works from the keyboard", async () => {
  history = [item(3, "다른 글"), item(1, "https://example.com"), item(2, "https://example.com/a", { has_refinement: true })];
  previews[2] = {
    content_type: "url",
    raw_text: "https://example.com/a?utm_source=x&id=1",
    default_refined_text: "https://example.com/a?id=1",
    diff_segments: [
      { kind: "equal", text: "https://example.com/a?" },
      { kind: "delete", text: "utm_source=x&" },
      { kind: "equal", text: "id=1" },
    ],
  };
  await open();
  expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
  await type("exa");
  await press({ key: "ArrowDown", code: "ArrowDown" });
  expect(document.querySelector("del")?.textContent).toBe("utm_source=x&");
  expect(shown()).toContain("https://example.com/a?id=1");
  await press({ key: "Enter", code: "Enter", shiftKey: true });
  expect(pasted).toEqual([{ id: 2, mode: { type: "SmartDefault" } }]);
});

test("a screen reader follows the choice", async () => {
  history = [item(1, "하나"), item(2, "둘")];
  await open();
  await press({ key: "ArrowDown", code: "ArrowDown" });
  expect(input().getAttribute("role")).toBe("combobox");
  const active = document.getElementById(input().getAttribute("aria-activedescendant") ?? "");
  expect(active?.getAttribute("role")).toBe("option");
  expect(active?.getAttribute("aria-selected")).toBe("true");
  expect(active?.textContent).toContain("둘");
  expect(document.querySelectorAll('[aria-selected="true"]')).toHaveLength(1);
});

test("the palette is reachable from the keyboard", async () => {
  history = [item(1, "하나")];
  previews[1] = { actions: [{ id: "text_upper", label: "대문자로", is_default: false }] };
  await open();
  await press({ key: "Tab", code: "Tab" });
  const active = () => document.getElementById(input().getAttribute("aria-activedescendant") ?? "");
  expect(active()?.textContent).toContain("대문자로");
  await press({ key: "ArrowDown", code: "ArrowDown" });
  expect(active()?.textContent).toContain("텍스트만 붙여넣기");
  await press({ key: "Enter", code: "Enter" });
  expect(pasted).toEqual([{ id: 1, mode: { type: "PlainText" } }]);
});

test("shows only the start of a huge text", async () => {
  history = [item(1, "가")];
  previews[1] = { raw_text: "가".repeat(1_000_000) };
  await open();
  const letters = shown().replace(/[^가]/g, "").length;
  expect(letters).toBeGreaterThanOrEqual(20_000);
  expect(letters).toBeLessThan(20_100);
  expect(shown()).toContain("앞부분만 표시합니다. 붙여넣을 때는 전체가 들어갑니다.");
});

test("a comparison skips long parts that stay the same", async () => {
  history = [item(1, "가")];
  previews[1] = {
    raw_text: "x",
    default_refined_text: "y",
    diff_segments: [
      { kind: "equal", text: "가".repeat(5000) },
      { kind: "delete", text: "\n" },
      { kind: "equal", text: "나".repeat(5000) },
    ],
  };
  await open();
  expect(shown().replace(/[^가나]/g, "").length).toBeLessThan(200);
  expect(document.querySelector("del")?.textContent).toBe("↵");
});

test("says why no comparison is shown", async () => {
  for (const [preview, expected] of [
    [
      { raw_text: "글", default_refined_text: "글", diff_segments: [{ kind: "equal", text: "글" }] },
      "글자는 그대로이고 서식만 지웁니다.",
    ],
    [{ raw_text: "글", default_refined_text: "글자" }, "글이 길어 바뀐 부분을 표시하지 않습니다."],
    [{ raw_text: "글" }, "정제할 내용이 없습니다."],
  ] as [Partial<ItemPreviewDto>, string][]) {
    history = [item(1, "글")];
    previews[1] = preview;
    await open();
    expect(shown()).toContain(expected);
  }
});

test("tells an empty history from an empty search", async () => {
  await open();
  expect(shown()).toContain("아직 복사한 내용이 없습니다. 아무 글이나 복사해 보세요.");
  await type("없는 말");
  expect(shown()).toContain("맞는 항목이 없습니다. Esc를 누르면 전체 목록으로 돌아갑니다.");
});

test("nothing stays on the page after the popup closes", async () => {
  history = [item(1, "비밀 글")];
  await open();
  expect(shown()).toContain("비밀 글");
  await act(() => emit("popup:hidden"));
  expect(shown()).not.toContain("비밀 글");
  expect(shown()).not.toContain("아직 복사한 내용이 없습니다.");
});

test("a closed popup does not follow new copies", async () => {
  await open();
  await act(() => emit("popup:hidden"));
  const before = searches;
  await act(() => emit("clipboard:updated", 1));
  await settle();
  expect(searches).toBe(before);
  await open();
  await act(() => emit("clipboard:updated", 1));
  await settle();
  expect(searches).toBe(before + 2);
});

test("a selected part of a revealed secret is copied privately", async () => {
  history = [item(1, "password=••••••••", { is_sensitive: true })];
  previews[1] = { raw_text: "hunter2", is_sensitive: true };
  await open();
  const copy = async () => {
    getSelection()!.selectAllChildren(document.querySelector("[data-selectable]")!);
    const event = new Event("copy", { bubbles: true, cancelable: true });
    input().blur();
    act(() => void document.body.dispatchEvent(event));
    await settle();
    return event.defaultPrevented;
  };
  expect(await copy()).toBe(false);
  await press({ key: "r", code: "KeyR", ctrlKey: true });
  expect(await copy()).toBe(true);
  expect(secrets).toEqual(["hunter2"]);
  expect(shown()).toContain("복사했습니다.");
  getSelection()!.removeAllRanges();
});

test("a pause is shown and can be ended", async () => {
  await act(() => emit("watcher:pause-changed", true));
  expect(shown()).toContain("일시정지 중");
  expect(shown()).toContain("다시 시작");
  await act(() => emit("watcher:pause-changed", false));
  expect(shown()).not.toContain("일시정지 중");
});

test("settings replace the list and give it back", async () => {
  history = [item(1, "하나")];
  await open();
  await act(() => emit("settings:shown"));
  await settle();
  expect(document.querySelector("h1")?.textContent).toBe("설정");
  expect(document.querySelector('[role="combobox"]')).toBeNull();
  const pressKey = async (key: string) => {
    const target = document.activeElement ?? document.body;
    act(() => void target.dispatchEvent(new KeyboardEvent("keydown", { key, code: key, bubbles: true, cancelable: true })));
    await settle();
  };
  await pressKey("Delete");
  await pressKey("Enter");
  expect(commands).not.toContain("delete_item");
  expect(pasted).toEqual([]);
  await pressKey("Escape");
  expect(document.activeElement).toBe(document.querySelector('[role="combobox"]'));
  expect(shown()).toContain("하나");
  expect(commands).not.toContain("hide_popup");
});

test("starts folded when it was folded last time", async () => {
  act(() => root.unmount());
  history = [item(1, "하나")];
  previews[1] = { raw_text: "미리보기 글" };
  isCompact = true;
  await start();
  expect(shown()).toContain("하나");
  expect(shown()).not.toContain("미리보기 글");
});

test("the window moves by the free parts of its bars, and a double click puts it back", async () => {
  history = [item(1, "가")];
  await open();
  const hold = (target: Element, more: MouseEventInit = {}) => {
    commands = [];
    act(() => {
      target.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true, detail: 1, ...more }));
    });
    return commands;
  };
  const checkGrips = (count: number) => {
    const grips = [...document.querySelectorAll("[data-grip]")];
    expect(grips).toHaveLength(count);
    for (const grip of grips) {
      expect(hold(grip)).toEqual(["start_drag"]);
      expect(hold(grip, { detail: 2 })).toEqual(["reset_position"]);
      expect(hold(grip, { button: 2 })).toEqual([]);
      for (const control of grip.querySelectorAll("button, input")) expect(hold(control)).toEqual([]);
    }
  };
  checkGrips(3);
  expect(hold(document.querySelector("[role=option]")!)).toEqual([]);
  await act(() => emit("settings:shown"));
  await settle();
  checkGrips(1);
});
