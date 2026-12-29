import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { AppSettingsDto } from "../types/ipc";
import { SettingsView } from "./SettingsView";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let stored: AppSettingsDto;
let expired = 0;
let failure: string | null = null;
let calls: [string, unknown][] = [];
let root: Root;

const argsOf = (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args);
const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 5)));
const shown = () => document.body.textContent ?? "";

function answer(command: string, args: Record<string, unknown>) {
  calls.push([command, args]);
  switch (command) {
    case "get_settings":
      return stored;
    case "list_source_apps":
      return ["chrome.exe", "KeePass.exe"];
    case "count_expired":
      return expired;
    case "update_settings":
      if (failure) throw failure;
      stored = args.settings as AppSettingsDto;
  }
  return null;
}

function field<T extends HTMLElement>(name: string) {
  const label = [...document.querySelectorAll("label")].find((entry) => entry.textContent?.includes(name));
  const found = label?.control ?? document.querySelector(`[aria-label="${name}"]`);
  if (!found) throw new Error(`no field ${name}`);
  return found as unknown as T;
}

function button(name: string) {
  const found = [...document.querySelectorAll("button")].find(
    (entry) => entry.textContent === name || entry.getAttribute("aria-label") === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
}

async function choose(name: string, value: string) {
  const select = field<HTMLSelectElement>(name);
  select.value = value;
  act(() => void select.dispatchEvent(new Event("change", { bubbles: true })));
  await settle();
}

async function type(name: string, text: string) {
  const input = field<HTMLInputElement>(name);
  // React only notices a value that was set behind its back.
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
  act(() => void input.dispatchEvent(new Event("input", { bubbles: true })));
  await settle();
}

async function click(target: HTMLElement, detail = 1) {
  act(() => void target.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, detail })));
  await settle();
}

const save = (detail?: number) => click(button("저장"), detail);

beforeEach(async () => {
  stored = {
    shortcut: "Alt+V",
    theme: "system",
    max_items: 1000,
    retention_days: 30,
    paste_delay_ms: 40,
    autostart: false,
    excluded_apps: [],
  };
  [expired, failure, calls] = [0, null, []];
  mockIPC((command, args) => answer(command, args as Record<string, unknown>));
  root = createRoot(document.body.appendChild(document.createElement("div")));
  act(() => root.render(<SettingsView />));
  await settle();
});

afterEach(async () => {
  act(() => root.unmount());
  await settle();
  clearMocks();
  document.body.replaceChildren();
});

test("saves what was changed", async () => {
  await choose("여는 단축키", "Ctrl+Shift");
  await choose("단축키 글자", "C");
  await choose("테마", "dark");
  await click(field("자동 실행"));
  await save();
  const settings = {
    shortcut: "Ctrl+Shift+C",
    theme: "dark",
    max_items: 1000,
    retention_days: 30,
    paste_delay_ms: 40,
    autostart: true,
    excluded_apps: [],
  };
  expect(argsOf("update_settings")).toEqual([{ settings }]);
  expect(document.querySelector('[role="status"]')?.textContent).toBe("저장했습니다.");
});

test("asks before lower limits remove history", async () => {
  const question = "저장하면 오래된 항목 12개가 지워집니다. 한 번 더 누르면 저장합니다.";
  expired = 12;
  await choose("보관 개수", "100");
  await save();
  expect(argsOf("count_expired")).toEqual([{ maxItems: 100, retentionDays: 30 }]);
  expect(shown()).toContain(question);
  // The second half of a double click is not an answer.
  await save(2);
  expect(argsOf("update_settings")).toHaveLength(0);

  await choose("보관 기간", "7");
  expect(shown()).not.toContain(question);
  await save();
  expect(shown()).toContain(question);
  expect(argsOf("update_settings")).toHaveLength(0);
  await save();
  expect(argsOf("update_settings")).toHaveLength(1);
});

test("asks nothing when no history would be lost", async () => {
  await choose("보관 개수", "100");
  await save();
  expect(argsOf("update_settings")).toHaveLength(1);
  expired = 12;
  await choose("보관 개수", "2000");
  await save();
  expect(argsOf("count_expired")).toHaveLength(1);
  expect(argsOf("update_settings")).toHaveLength(2);
});

test("an app that was typed but not added is saved too", async () => {
  await type("저장하지 않을 앱", "KeePass");
  await save();
  expect(argsOf("update_settings")).toMatchObject([{ settings: { excluded_apps: ["KeePass"] } }]);
});

test("Enter adds an app once, and it can be taken out again", async () => {
  const enter = async () => {
    const event = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    act(() => void field("저장하지 않을 앱").dispatchEvent(event));
    await settle();
    return event.defaultPrevented;
  };
  await type("저장하지 않을 앱", "a.exe");
  expect(await enter()).toBe(true);
  await type("저장하지 않을 앱", " A.EXE ");
  await click(button("추가"));
  await type("저장하지 않을 앱", "b.exe");
  await enter();
  expect(argsOf("update_settings")).toHaveLength(0);
  await click(button("b.exe 빼기"));
  await save();
  expect(argsOf("update_settings")).toMatchObject([{ settings: { excluded_apps: ["a.exe"] } }]);
});

test("a double click never clears the history", async () => {
  const clear = button("기록 모두 지우기");
  await click(clear, 1);
  await click(clear, 2);
  expect(argsOf("clear_history")).toHaveLength(0);
  expect(clear.textContent).toBe("정말 지우기");
  await click(clear, 1);
  expect(argsOf("clear_history")).toHaveLength(1);
  expect(shown()).toContain("기록을 지웠습니다.");
  expect(clear.textContent).toBe("기록 모두 지우기");
});

test("leaving the button takes the question back", async () => {
  const clear = button("기록 모두 지우기");
  clear.focus();
  await click(clear);
  act(() => clear.blur());
  await settle();
  expect(clear.textContent).toBe("기록 모두 지우기");
  await click(clear);
  expect(argsOf("clear_history")).toHaveLength(0);
});

test("keeps what was entered when saving fails", async () => {
  failure = "다른 프로그램이 Ctrl+Alt+V 단축키를 쓰고 있습니다.";
  await choose("여는 단축키", "Ctrl+Alt");
  await save();
  expect(document.querySelector('[role="alert"]')?.textContent).toBe(failure);
  expect(field<HTMLSelectElement>("여는 단축키").value).toBe("Ctrl+Alt");
});

test("a screen reader hears what the clear button does", async () => {
  const clear = button("기록 모두 지우기");
  // A label would replace the button's own name.
  expect(clear.labels).toHaveLength(0);
  // Only a change inside an element that is already there is announced reliably.
  const status = document.querySelector('[role="status"]');
  expect(status?.textContent).toBe("");
  await click(clear);
  expect(status?.isConnected).toBe(true);
  expect(status?.textContent).toBe("고정하지 않은 기록을 모두 지웁니다. 되돌릴 수 없습니다.");
});
