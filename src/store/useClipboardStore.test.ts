import { afterEach, beforeEach, expect, test } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { ClipboardItemDto, ItemPreviewDto } from "../types/ipc";
import { paletteEntries, useClipboardStore } from "./useClipboardStore";

interface Call {
  command: string;
  args: Record<string, unknown>;
  answer: (value?: unknown) => Promise<void>;
  fail: (reason: string) => Promise<void>;
}

// Every command waits here until the test answers it.
let calls: Call[] = [];
const store = () => useClipboardStore.getState();
const settle = () => new Promise<void>((done) => setTimeout(done));
const callsOf = (command: string) => calls.filter((call) => call.command === command);

function last(command: string) {
  const call = callsOf(command).pop();
  if (!call) throw new Error(`${command} was not called`);
  return call;
}

function item(id: number, more: Partial<ClipboardItemDto> = {}): ClipboardItemDto {
  return {
    id,
    content_type: "plain_text",
    preview_snippet: `항목 ${id}`,
    thumb_path: null,
    metadata_json: "{}",
    has_refinement: false,
    is_sensitive: false,
    source_app_name: null,
    source_app_exe: null,
    is_pinned: false,
    last_used_at: 0,
    ...more,
  };
}

function preview(id: number, more: Partial<ItemPreviewDto> = {}): ItemPreviewDto {
  return {
    id,
    content_type: "plain_text",
    raw_text: `항목 ${id}`,
    image_path: null,
    default_refined_text: null,
    diff_segments: [],
    actions: [],
    is_sensitive: false,
    ...more,
  };
}

async function show(...items: ClipboardItemDto[]) {
  store().load();
  await last("query_history").answer(items);
}

const ids = () => store().items.map((shown) => shown.id);

beforeEach(() => {
  mockIPC((command, args) => {
    return new Promise((resolve, reject) => {
      calls.push({
        command,
        args: args as Record<string, unknown>,
        answer: (value = null) => (resolve(value), settle()),
        fail: (reason) => (reject(reason), settle()),
      });
    });
  });
  store().reset();
  useClipboardStore.setState({ isCompact: false, isPaused: false });
  calls = [];
});

afterEach(clearMocks);

test("pastes from the new results when Enter comes first", async () => {
  await show(item(1), item(2));
  store().setQuery("b");
  store().paste({ type: "Raw" });
  store().paste({ type: "Raw" });
  await settle();
  expect(callsOf("execute_paste")).toHaveLength(0);
  await last("query_history").answer([item(2)]);
  expect(callsOf("execute_paste").map((call) => call.args)).toEqual([{ id: 2, mode: { type: "Raw" } }]);
  await last("execute_paste").answer("pasted");
  expect(store().message).toBeNull();
});

test("a paste follows the newest of several searches", async () => {
  await show(item(1));
  store().setQuery("b");
  const older = last("query_history");
  store().pasteNumber(1);
  store().load();
  await older.answer([item(7), item(8)]);
  expect(callsOf("execute_paste")).toHaveLength(0);
  await last("query_history").answer([item(4), item(5)]);
  expect(last("execute_paste").args.id).toBe(5);
  await last("execute_paste").answer("pasted");
});

test("closing the popup calls off a waiting paste", async () => {
  await show(item(1));
  store().setQuery("b");
  const search = last("query_history");
  store().paste({ type: "Raw" });
  store().reset();
  await search.answer([item(2)]);
  expect(callsOf("execute_paste")).toHaveLength(0);
  expect(ids()).toEqual([]);
});

test("says when an item was only copied, and why a paste failed", async () => {
  await show(item(1));
  store().paste({ type: "CopyOnly" });
  await settle();
  await last("execute_paste").answer("copied");
  expect(store().message).toEqual({
    kind: "status",
    text: "복사했습니다. 붙여넣을 곳에서 Ctrl+V를 누르세요.",
  });
  store().paste({ type: "Raw" });
  await settle();
  await last("execute_paste").fail("이유");
  expect(store().message).toEqual({ kind: "error", text: "이유" });
});

test("a slow older search never replaces a newer one", async () => {
  store().setQuery("a");
  const older = last("query_history");
  store().setQuery("ab");
  await last("query_history").answer([item(2)]);
  await older.answer([item(1)]);
  expect(ids()).toEqual([2]);
  expect(last("query_history").args).toEqual({ text: "ab", filter: "all", limit: 100, offset: 0 });
});

test("keeps the choice when something new is copied", async () => {
  await show(item(1), item(2));
  store().select(1);
  await show(item(3), item(1), item(2));
  expect(store().selectedId).toBe(1);
});

test("chooses the neighbour after a removal", async () => {
  await show(item(1), item(2), item(3));
  store().select(2);
  await show(item(1), item(3));
  expect(store().selectedId).toBe(3);
  await show(item(1));
  expect(store().selectedId).toBe(1);
});

test("moves made before the results arrive are not lost", async () => {
  await show(item(1), item(2));
  store().setQuery("b");
  store().move(1);
  store().paste({ type: "Raw" });
  await last("query_history").answer([item(4), item(5), item(6)]);
  expect(store().selectedId).toBe(5);
  expect(last("execute_paste").args.id).toBe(5);
  await last("execute_paste").answer("pasted");
  store().setQuery("");
  await last("query_history").answer([item(1), item(2)]);
  expect(store().selectedId).toBe(1);
});

test("a failed search leaves nothing to paste", async () => {
  await show(item(1));
  store().setQuery("b");
  await last("query_history").fail("이유");
  expect(ids()).toEqual([]);
  expect(store().message).toEqual({ kind: "error", text: "기록을 불러오지 못했습니다. 이유" });
  await store().paste({ type: "Raw" });
  expect(callsOf("execute_paste")).toHaveLength(0);
  await show(item(1));
  expect(store().message).toBeNull();
});

test("reveals only until the choice moves", async () => {
  await show(item(1, { is_sensitive: true }), item(2));
  await last("get_item_preview").answer(preview(1, { is_sensitive: true }));
  store().toggleReveal();
  const late = last("get_item_preview");
  expect(late.args).toEqual({ id: 1, reveal: true });
  store().move(1);
  expect(last("get_item_preview").args).toEqual({ id: 2, reveal: false });
  await late.answer(preview(1, { raw_text: "비밀" }));
  expect(store().preview).toBeNull();
  expect(store().isRevealed).toBe(false);

  const count = callsOf("get_item_preview").length;
  store().toggleReveal();
  expect(callsOf("get_item_preview")).toHaveLength(count);

  store().move(-1);
  store().toggleReveal();
  const closed = last("get_item_preview");
  store().reset();
  await closed.answer(preview(1, { raw_text: "비밀" }));
  expect(store().preview).toBeNull();
  expect(store().isRevealed).toBe(false);
});

test("a second press hides the original at once", async () => {
  await show(item(1, { is_sensitive: true }));
  store().toggleReveal();
  await last("get_item_preview").answer(preview(1, { raw_text: "비밀", is_sensitive: true }));
  expect(store().isRevealed).toBe(true);
  store().toggleReveal();
  expect(store().preview).toBeNull();
  expect(store().isRevealed).toBe(false);
  expect(last("get_item_preview").args).toEqual({ id: 1, reveal: false });
});

test("asks again before deleting a pinned item", async () => {
  await show(item(1, { is_pinned: true }), item(2, { is_pinned: true }), item(3));
  const warning = { kind: "status", text: "고정한 항목입니다. 한 번 더 누르면 삭제합니다." };
  store().remove();
  expect(callsOf("delete_item")).toHaveLength(0);
  expect(store().message).toEqual(warning);
  store().move(1);
  expect(store().message).toBeNull();
  store().remove();
  expect(callsOf("delete_item")).toHaveLength(0);
  store().remove();
  expect(last("delete_item").args).toEqual({ id: 2 });
  await last("delete_item").answer();
  store().move(1);
  store().remove();
  expect(last("delete_item").args).toEqual({ id: 3 });
});

test("escape goes back one step at a time", async () => {
  await show(item(1));
  await last("get_item_preview").answer(preview(1));
  store().setFilter("url");
  store().setQuery("b");
  await last("query_history").answer([item(1)]);
  store().togglePalette();
  expect(store().paletteIndex).toBe(0);
  store().escape();
  expect([store().paletteIndex, store().query, store().filter]).toEqual([null, "b", "url"]);
  store().escape();
  expect([store().query, store().filter]).toEqual(["", "all"]);
  expect(last("query_history").args).toMatchObject({ text: "", filter: "all" });
  expect(callsOf("hide_popup")).toHaveLength(0);
  store().escape();
  expect(callsOf("hide_popup")).toHaveLength(1);
});

test("the palette lists refinements first", async () => {
  const actions = [
    { id: "url_clean", label: "정리", is_default: true },
    { id: "url_markdown", label: "마크다운", is_default: false },
  ];
  await show(item(1, { is_sensitive: true }), item(2));
  store().togglePalette();
  expect(paletteEntries(store())).toEqual([]);
  await last("get_item_preview").answer(preview(1, { actions, is_sensitive: true }));
  const entries = paletteEntries(store());
  expect(entries.map((entry) => entry.id)).toEqual([
    "url_clean",
    "url_markdown",
    "plain",
    "copy",
    "pin",
    "reveal",
    "delete",
  ]);
  store().move(1);
  expect([store().paletteIndex, store().selectedId]).toEqual([1, 1]);
  store().runPalette();
  await settle();
  expect(store().paletteIndex).toBeNull();
  expect(last("execute_paste").args).toEqual({ id: 1, mode: { type: "Action", action_id: "url_markdown" } });
  await last("execute_paste").answer("pasted");

  store().move(1);
  await last("get_item_preview").answer(preview(2));
  expect(paletteEntries(store()).map((entry) => entry.id)).toEqual(["plain", "copy", "pin", "delete"]);
});

test("a palette opened too early waits for its entries", async () => {
  const actions = [{ id: "url_clean", label: "정리", is_default: true }];
  await show(item(1), item(2));
  store().setQuery("b");
  store().togglePalette();
  store().move(1);
  store().move(-1);
  store().runPalette();
  await last("query_history").answer([item(2)]);
  expect(callsOf("execute_paste")).toHaveLength(0);
  await last("get_item_preview").answer(preview(2, { actions }));
  expect(callsOf("execute_paste").map((call) => call.args)).toEqual([
    { id: 2, mode: { type: "Action", action_id: "url_clean" } },
  ]);
  expect(store().paletteIndex).toBeNull();
  await last("execute_paste").answer("pasted");
});

test("closing the palette calls off a waiting action", async () => {
  await show(item(1));
  store().togglePalette();
  store().runPalette();
  store().escape();
  await last("get_item_preview").answer(preview(1));
  expect(callsOf("execute_paste")).toHaveLength(0);
});

test("a failed preview closes the palette", async () => {
  await show(item(1));
  store().togglePalette();
  await last("get_item_preview").fail("이유");
  expect(store().paletteIndex).toBeNull();
  expect(store().message).toEqual({ kind: "error", text: "미리보기를 만들지 못했습니다. 이유" });
});

test("revealing unfolds the preview", async () => {
  await show(item(1, { is_sensitive: true }));
  store().toggleCompact();
  store().toggleReveal();
  expect(store().isCompact).toBe(false);
  expect(last("set_compact").args).toEqual({ compact: false });
  expect(last("get_item_preview").args).toEqual({ id: 1, reveal: true });
});

test("loads more near the end", async () => {
  const many = (count: number) => Array.from({ length: count }, (_, index) => item(index + 1));
  await show(...many(100));
  const count = callsOf("query_history").length;
  store().select(89);
  store().move(1);
  expect(callsOf("query_history")).toHaveLength(count);
  store().move(1);
  expect(last("query_history").args).toMatchObject({ limit: 200, offset: 0 });
  store().move(1);
  expect(callsOf("query_history")).toHaveLength(count + 1);
  await last("query_history").answer(many(150));
  expect(store().selectedId).toBe(92);
  store().select(149);
  store().move(1);
  store().loadMore();
  expect(callsOf("query_history")).toHaveLength(count + 1);
});

test("folding and pausing outlast the popup", async () => {
  store().toggleCompact();
  expect(last("set_compact").args).toEqual({ compact: true });
  store().togglePause();
  await last("toggle_pause").answer(true);
  store().reset();
  expect([store().isCompact, store().isPaused]).toEqual([true, true]);
});

test("opening the settings hides a revealed original", async () => {
  await show(item(1, { is_sensitive: true }));
  await last("get_item_preview").answer(preview(1, { is_sensitive: true }));
  store().toggleReveal();
  await last("get_item_preview").answer(preview(1, { is_sensitive: true, raw_text: "hunter2" }));
  expect(store().isRevealed).toBe(true);
  store().togglePalette();

  store().openSettings();
  expect(store()).toMatchObject({ isSettingsOpen: true, isRevealed: false, preview: null, paletteIndex: null });
  expect(last("keep_open").args).toEqual({ keep: true });
  store().closeSettings();
  expect(store().isSettingsOpen).toBe(false);
  expect(last("keep_open").args).toEqual({ keep: false });
  await last("query_history").answer([item(1, { is_sensitive: true })]);
  expect(last("get_item_preview").args).toEqual({ id: 1, reveal: false });

  store().openSettings();
  store().reset();
  expect(store().isSettingsOpen).toBe(false);
});

test("a number means the row that was visible", async () => {
  await show(item(1), item(2), item(3));
  store().load();
  store().pasteNumber(1);
  await last("query_history").answer([item(9), item(1), item(2), item(3)]);
  expect(callsOf("execute_paste").map((call) => call.args)).toEqual([{ id: 2, mode: { type: "Raw" } }]);
  await last("execute_paste").answer("pasted");
});

test("a number typed after a new search means its results", async () => {
  await show(item(1), item(2));
  store().setQuery("b");
  store().pasteNumber(0);
  await settle();
  expect(callsOf("execute_paste")).toHaveLength(0);
  await last("query_history").answer([item(7)]);
  expect(last("execute_paste").args.id).toBe(7);
  await last("execute_paste").answer("pasted");
});

test("a fresh pin is asked about before deleting", async () => {
  await show(item(1));
  store().togglePin();
  await last("toggle_pin").answer(true);
  store().remove();
  expect(callsOf("delete_item")).toHaveLength(0);
  expect(store().message?.text).toBe("고정한 항목입니다. 한 번 더 누르면 삭제합니다.");
});

test("pressing reveal twice ends hidden", async () => {
  await show(item(1, { is_sensitive: true }));
  await last("get_item_preview").answer(preview(1, { is_sensitive: true }));
  store().toggleReveal();
  const revealing = last("get_item_preview");
  store().toggleReveal();
  expect(last("get_item_preview").args).toEqual({ id: 1, reveal: false });
  await revealing.answer(preview(1, { is_sensitive: true, raw_text: "hunter2" }));
  expect(store().preview).toBeNull();
  await last("get_item_preview").answer(preview(1, { is_sensitive: true }));
  expect(store()).toMatchObject({ isRevealed: false, preview: { raw_text: "항목 1" } });
});

test("a failed reveal can be tried again", async () => {
  await show(item(1, { is_sensitive: true }));
  store().toggleReveal();
  await last("get_item_preview").fail("오류");
  store().toggleReveal();
  expect(last("get_item_preview").args).toEqual({ id: 1, reveal: true });
});
