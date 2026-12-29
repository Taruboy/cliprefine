import { invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import type { ClipboardItemDto, Filter, ItemPreviewDto, PasteMode, PasteOutcome } from "../types/ipc";

export interface PaletteEntry {
  id: string;
  label: string;
  keys?: string;
  run: () => void;
}

interface ClipboardStore {
  query: string;
  filter: Filter;
  items: ClipboardItemDto[];
  // False until the first results are there, so that nothing is called empty too early.
  isLoaded: boolean;
  selectedId: number | null;
  // Null until it belongs to the chosen item.
  preview: ItemPreviewDto | null;
  isRevealed: boolean;
  isCompact: boolean;
  isPaused: boolean;
  // Null while the palette is closed.
  paletteIndex: number | null;
  showsNumbers: boolean;
  isSettingsOpen: boolean;
  message: { kind: "status" | "error"; text: string } | null;

  load(): Promise<void>;
  loadMore(): void;
  reset(): void;
  setQuery(query: string): void;
  setFilter(filter: Filter): void;
  select(id: number): void;
  move(step: 1 | -1): void;
  // The chosen item, unless another one is named.
  paste(mode: PasteMode, id?: number): Promise<void>;
  pasteNumber(index: number): Promise<void>;
  togglePin(): Promise<void>;
  remove(): Promise<void>;
  toggleReveal(): void;
  copySecret(text: string): Promise<void>;
  toggleCompact(): void;
  togglePause(): Promise<void>;
  togglePalette(): void;
  runPalette(index?: number): Promise<void>;
  escape(): void;
  openSettings(): void;
  closeSettings(): void;
}

const PAGE = 100;
// The same as MAX_PAGE in commands/history.rs.
const MAX_ITEMS = 2000;
const LOAD_FAILED = "기록을 불러오지 못했습니다.";
const COPIED = "복사했습니다. 붙여넣을 곳에서 Ctrl+V를 누르세요.";
const CONFIRM_DELETE = "고정한 항목입니다. 한 번 더 누르면 삭제합니다.";

const EMPTY = {
  query: "",
  filter: "all" as Filter,
  items: [],
  isLoaded: false,
  selectedId: null,
  preview: null,
  isRevealed: false,
  paletteIndex: null,
  showsNumbers: false,
  isSettingsOpen: false,
  message: null,
};

const clamp = (index: number, length: number) => Math.max(0, Math.min(index, length - 1));

/** The chosen item, or the nearest one that is left of the old list, the following ones first. */
function keepChoice(chosen: number, old: ClipboardItemDto[], found: ClipboardItemDto[]) {
  const index = old.findIndex((item) => item.id === chosen);
  const nearest = [...old.slice(index), ...old.slice(0, index).reverse()];
  const left = new Set(found.map((item) => item.id));
  return nearest.find((item) => left.has(item.id))?.id ?? found[0]?.id ?? null;
}

export const useClipboardStore = create<ClipboardStore>()((set, get) => {
  // Each number tells an answer that is still wanted from one that comes too late.
  let session = 0;
  let searchNumber = 0;
  let previewNumber = 0;
  let search = Promise.resolve();
  let previewing = Promise.resolve();
  let isSearching = false;
  let isPasting = false;
  let limit = PAGE;
  let hasMore = false;
  // How far the user moved before the results arrived.
  let earlySteps = 0;
  // What was asked for last, also while the answer is on its way.
  let wantsReveal = false;

  const chosen = () => get().items.find((item) => item.id === get().selectedId);
  const fail = (error: unknown) => set({ message: { kind: "error", text: String(error) } });

  async function runSearch(number: number) {
    const { query, filter } = get();
    const requested = limit;
    try {
      const args = { text: query, filter, limit: requested, offset: 0 };
      const found = await invoke<ClipboardItemDto[]>("query_history", args);
      if (number !== searchNumber) return;
      const { items, selectedId, message, paletteIndex } = get();
      const id =
        selectedId === null
          ? (found[clamp(earlySteps, found.length)]?.id ?? null)
          : keepChoice(selectedId, items, found);
      hasMore = found.length >= requested && requested < MAX_ITEMS;
      set({
        items: found,
        isLoaded: true,
        message: message?.text.startsWith(LOAD_FAILED) ? null : message,
      });
      choose(id);
      // A palette that was opened before the results arrived is meant for them.
      if (selectedId === null) set({ paletteIndex: id === null ? null : paletteIndex });
    } catch (e) {
      if (number !== searchNumber) return;
      hasMore = false;
      choose(null);
      set({ items: [], isLoaded: true, paletteIndex: null });
      fail(`${LOAD_FAILED} ${e}`);
    }
    isSearching = false;
    earlySteps = 0;
  }

  /** Everything that belongs to the previous choice goes with it. */
  function choose(id: number | null) {
    if (id === get().selectedId) return;
    previewNumber += 1;
    wantsReveal = false;
    set({ selectedId: id, preview: null, isRevealed: false, paletteIndex: null, message: null });
    if (id !== null) previewing = showPreview(id, false);
  }

  async function showPreview(id: number, reveal: boolean) {
    const number = ++previewNumber;
    try {
      const preview = await invoke<ItemPreviewDto>("get_item_preview", { id, reveal });
      if (number !== previewNumber) return;
      set({ preview, isRevealed: reveal });
      const { paletteIndex } = get();
      if (paletteIndex !== null) set({ paletteIndex: clamp(paletteIndex, paletteEntries(get()).length) });
    } catch (e) {
      if (number !== previewNumber) return;
      wantsReveal = false;
      set({ paletteIndex: null });
      fail(`미리보기를 만들지 못했습니다. ${e}`);
    }
  }

  // Another search may start meanwhile, and only the newest one shows its results.
  async function searchDone() {
    for (let awaited; awaited !== search; ) {
      awaited = search;
      await awaited;
    }
  }

  async function previewDone() {
    await searchDone();
    for (let awaited; awaited !== previewing; ) {
      awaited = previewing;
      await awaited;
    }
  }

  function startSearch(change: { query?: string; filter?: Filter }) {
    choose(null);
    set({ ...change, message: null, paletteIndex: null });
    limit = PAGE;
    earlySteps = 0;
    get().load();
  }

  return {
    ...EMPTY,
    isCompact: false,
    isPaused: false,

    load() {
      searchNumber += 1;
      isSearching = true;
      search = runSearch(searchNumber);
      return search;
    },

    loadMore() {
      if (!hasMore || isSearching) return;
      limit += PAGE;
      get().load();
    },

    reset() {
      session += 1;
      searchNumber += 1;
      previewNumber += 1;
      search = Promise.resolve();
      isSearching = false;
      limit = PAGE;
      hasMore = false;
      earlySteps = 0;
      wantsReveal = false;
      set(EMPTY);
    },

    setQuery: (query) => startSearch({ query }),
    setFilter: (filter) => startSearch({ filter }),
    select: (id) => choose(id),

    move(step) {
      const { items, selectedId, paletteIndex } = get();
      if (paletteIndex !== null) {
        // Without a preview the entries are not known yet. They set the limit when they arrive.
        const count = get().preview ? paletteEntries(get()).length : Infinity;
        set({ paletteIndex: clamp(paletteIndex + step, count) });
        return;
      }
      if (selectedId === null) {
        if (isSearching) earlySteps = Math.max(0, earlySteps + step);
        return;
      }
      const index = clamp(items.findIndex((item) => item.id === selectedId) + step, items.length);
      choose(items[index]?.id ?? null);
      if (index >= items.length - 10) get().loadMore();
    },

    async paste(mode, named) {
      if (isPasting) return;
      isPasting = true;
      const started = session;
      try {
        if (named === undefined) await searchDone();
        if (session !== started) return;
        const id = named ?? get().selectedId;
        if (id === null) return;
        set({ message: null, paletteIndex: null });
        const outcome = await invoke<PasteOutcome>("execute_paste", { id, mode });
        if (outcome === "copied" && session === started) {
          set({ message: { kind: "status", text: COPIED } });
        }
      } catch (e) {
        if (session === started) fail(e);
      } finally {
        isPasting = false;
      }
    },

    async pasteNumber(index) {
      const started = session;
      // The list may be loading again, but the number belongs to the row that is visible. Without
      // a choice the visible rows are those of an earlier search.
      if (get().selectedId === null) await searchDone();
      const id = get().items[index]?.id;
      if (session === started && id !== undefined) await get().paste({ type: "Raw" }, id);
    },

    async togglePin() {
      const id = get().selectedId;
      if (id === null) return;
      set({ message: null });
      try {
        const is_pinned = await invoke<boolean>("toggle_pin", { id });
        // The order follows with the next `clipboard:updated`, but `remove` may come first.
        set({ items: get().items.map((item) => (item.id === id ? { ...item, is_pinned } : item)) });
      } catch (e) {
        fail(e);
      }
    },

    async remove() {
      const item = chosen();
      if (!item) return;
      if (item.is_pinned && get().message?.text !== CONFIRM_DELETE) {
        set({ message: { kind: "status", text: CONFIRM_DELETE } });
        return;
      }
      set({ message: null });
      await invoke("delete_item", { id: item.id }).catch(fail);
    },

    toggleReveal() {
      const item = chosen();
      if (!item?.is_sensitive) return;
      wantsReveal = !wantsReveal;
      if (!wantsReveal) set({ preview: null, isRevealed: false });
      else if (get().isCompact) get().toggleCompact();
      previewing = showPreview(item.id, wantsReveal);
    },

    async copySecret(text) {
      try {
        await invoke("copy_secret", { text });
        set({ message: { kind: "status", text: COPIED } });
      } catch (e) {
        fail(e);
      }
    },

    toggleCompact() {
      const compact = !get().isCompact;
      set({ isCompact: compact });
      invoke("set_compact", { compact }).catch(fail);
    },

    async togglePause() {
      try {
        set({ isPaused: await invoke<boolean>("toggle_pause") });
      } catch (e) {
        fail(e);
      }
    },

    togglePalette() {
      const { paletteIndex, selectedId } = get();
      if (paletteIndex !== null) set({ paletteIndex: null });
      else if (selectedId !== null || isSearching) set({ paletteIndex: 0 });
    },

    async runPalette(index) {
      await previewDone();
      const { paletteIndex } = get();
      // Closed while waiting, or already run by an earlier press.
      if (paletteIndex === null) return;
      const entry = paletteEntries(get())[index ?? paletteIndex];
      if (!entry) return;
      set({ paletteIndex: null });
      entry.run();
    },

    escape() {
      const { paletteIndex, query, filter } = get();
      if (paletteIndex !== null) set({ paletteIndex: null });
      else if (query !== "" || filter !== "all") startSearch({ query: "", filter: "all" });
      else invoke("hide_popup").catch(fail);
    },

    openSettings() {
      // The list starts over afterwards, so that nothing revealed comes back with it.
      choose(null);
      set({ isSettingsOpen: true, message: null, paletteIndex: null, showsNumbers: false });
      invoke("keep_open", { keep: true }).catch(fail);
    },

    closeSettings() {
      set({ isSettingsOpen: false });
      invoke("keep_open", { keep: false }).catch(fail);
      get().load();
    },
  };
});

/** Empty until the preview is there: the entries must not move while the user chooses one. */
export function paletteEntries(store: ClipboardStore): PaletteEntry[] {
  const { preview } = store;
  const item = store.items.find(({ id }) => id === store.selectedId);
  if (!item || !preview) return [];
  const entries: PaletteEntry[] = preview.actions.map(({ id, label, is_default }) => ({
    id,
    label,
    keys: is_default ? "Shift+Enter" : undefined,
    run: () => store.paste({ type: "Action", action_id: id }),
  }));
  if (item.content_type !== "image") {
    const run = () => store.paste({ type: "PlainText" });
    entries.push({ id: "plain", label: "텍스트만 붙여넣기", keys: "Ctrl+Enter", run });
  }
  entries.push(
    { id: "copy", label: "복사만 하기", keys: "Ctrl+C", run: () => store.paste({ type: "CopyOnly" }) },
    { id: "pin", label: item.is_pinned ? "고정 해제" : "고정", keys: "Ctrl+D", run: store.togglePin },
  );
  if (item.is_sensitive) {
    const label = store.isRevealed ? "다시 가리기" : "가려진 부분 보기";
    entries.push({ id: "reveal", label, keys: "Ctrl+R", run: store.toggleReveal });
  }
  entries.push({ id: "delete", label: "삭제", keys: "Delete", run: store.remove });
  return entries;
}
