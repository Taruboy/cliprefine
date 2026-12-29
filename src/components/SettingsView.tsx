import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { X } from "lucide-react";
import { useClipboardStore } from "../store/useClipboardStore";
import type { AppSettingsDto, Theme } from "../types/ipc";

// The same as in shortcut.rs. Digits are left out, because Alt+1 to Alt+9 paste an item.
const MODIFIERS = ["Alt", "Ctrl+Alt", "Ctrl+Shift"];
const LETTERS = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const THEMES: [Theme, string][] = [
  ["system", "Windows 설정 따르기"],
  ["light", "밝게"],
  ["dark", "어둡게"],
];
const MAX_ITEMS = [100, 500, 1000, 2000];
const RETENTION_DAYS = [7, 30, 90, 365];
const PASTE_DELAYS: [number, string][] = [
  [40, "짧게"],
  [100, "보통"],
  [200, "길게"],
];

const control = "h-7 rounded border border-muted bg-card px-1.5";
const button = `${control} px-3 whitespace-nowrap hover:border-ink`;

/** Without an `id` the control has a name of its own, which a label would replace. */
function Row({ label, id, note, children }: { label: string; id?: string; note?: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[104px_minmax(0,1fr)] items-start gap-3">
      {id ? (
        <label htmlFor={id} className="pt-1">
          {label}
        </label>
      ) : (
        <span className="pt-1">{label}</span>
      )}
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1.5">
        {children}
        {note && <span className="text-xs text-muted">{note}</span>}
      </div>
    </div>
  );
}

/** Names that differ only in case are the same program. */
function withApp(apps: string[], entry: string) {
  const name = entry.trim();
  const isKnown = apps.some((app) => app.toLowerCase() === name.toLowerCase());
  return name === "" || isKnown ? apps : [...apps, name];
}

/** Takes the place of the list. Nothing changes until it is saved. */
export function SettingsView() {
  const close = useClipboardStore((store) => store.closeSettings);
  const [saved, setSaved] = useState<AppSettingsDto | null>(null);
  const [draft, setDraft] = useState<AppSettingsDto | null>(null);
  const [entry, setEntry] = useState("");
  const [sourceApps, setSourceApps] = useState<string[]>([]);
  // What the next press of the same button does for real.
  const [confirming, setConfirming] = useState<"save" | "clear" | null>(null);
  const [message, setMessage] = useState<{ kind: "status" | "error"; text: string } | null>(null);
  const isBusy = useRef(false);
  const entryRef = useRef<HTMLInputElement>(null);

  const tell = (text: string) => setMessage({ kind: "status", text });
  const fail = (error: unknown) => {
    setConfirming(null);
    setMessage({ kind: "error", text: String(error) });
  };

  async function read() {
    const settings = await invoke<AppSettingsDto>("get_settings");
    setSaved(settings);
    setDraft(settings);
  }

  useEffect(() => {
    read().catch(fail);
    // The names can also be typed in.
    invoke<string[]>("list_source_apps").then(setSourceApps, () => {});
  }, []);

  // On the window, because removing a focused button leaves the focus nowhere.
  useEffect(() => {
    function onKeyDown(event: globalThis.KeyboardEvent) {
      if (event.key === "Escape" && !event.isComposing && !event.repeat) close();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [close]);

  /** An answer only counts for what was asked, so every change takes the question back. */
  function forget() {
    setConfirming(null);
    setMessage(null);
  }

  function change(part: Partial<AppSettingsDto>) {
    forget();
    setDraft((old) => old && { ...old, ...part });
  }

  function addApp() {
    if (!draft) return;
    change({ excluded_apps: withApp(draft.excluded_apps, entry) });
    setEntry("");
    entryRef.current?.focus();
  }

  /** One at a time. */
  async function run(action: () => Promise<void>) {
    if (isBusy.current) return;
    isBusy.current = true;
    try {
      await action();
    } catch (e) {
      fail(e);
    } finally {
      isBusy.current = false;
    }
  }

  async function save() {
    if (!saved || !draft) return;
    const { max_items, retention_days } = draft;
    const isLess = max_items < saved.max_items || retention_days < saved.retention_days;
    if (isLess && confirming !== "save") {
      const args = { maxItems: max_items, retentionDays: retention_days };
      const count = await invoke<number>("count_expired", args);
      if (count > 0) {
        setConfirming("save");
        tell(`저장하면 오래된 항목 ${count.toLocaleString()}개가 지워집니다. 한 번 더 누르면 저장합니다.`);
        return;
      }
    }
    // Someone who typed a name and forgot to add it still expects it to be excluded.
    const settings = { ...draft, excluded_apps: withApp(draft.excluded_apps, entry) };
    await invoke("update_settings", { settings });
    // Shows the names as they were understood.
    await read();
    setEntry("");
    setConfirming(null);
    tell("저장했습니다.");
  }

  async function clear() {
    if (confirming !== "clear") {
      setConfirming("clear");
      tell("고정하지 않은 기록을 모두 지웁니다. 되돌릴 수 없습니다.");
      return;
    }
    await invoke("clear_history");
    setConfirming(null);
    tell("기록을 지웠습니다.");
  }

  function onKeyDown(event: KeyboardEvent) {
    // A held Enter would answer the question it has just raised.
    if (event.key === "Enter" && event.repeat) event.preventDefault();
    // Windows would move the focus to the window's menu.
    if (event.key === "Alt") event.preventDefault();
  }

  /** The second click of a double click is not an answer either. */
  const isSecondClick = (event: MouseEvent) => event.detail > 1;

  const cut = draft?.shortcut.lastIndexOf("+") ?? 0;
  const modifiers = draft?.shortcut.slice(0, cut);
  const letter = draft?.shortcut.slice(cut + 1);

  return (
    <form
      className="grid h-screen grid-rows-[44px_minmax(0,1fr)_auto]"
      onKeyDown={onKeyDown}
      onKeyUp={(event) => event.key === "Alt" && event.preventDefault()}
      onSubmit={(event) => {
        event.preventDefault();
        run(save);
      }}
    >
      <header data-grip className="flex items-center justify-between border-b border-line px-4">
        <h1 className="text-[15px] font-semibold">설정</h1>
        <button type="button" onClick={close} className="rounded px-1.5 py-0.5 text-xs text-muted hover:text-ink">
          <kbd className="text-ink">Esc</kbd> 닫기
        </button>
      </header>

      <div className="flex flex-col gap-3 overflow-y-auto px-4 py-3">
        {draft && (
          <>
            <Row label="여는 단축키" id="modifiers">
              <select
                id="modifiers"
                autoFocus
                value={modifiers}
                onChange={(event) => change({ shortcut: `${event.target.value}+${letter}` })}
                className={control}
              >
                {MODIFIERS.map((name) => (
                  <option key={name}>{name}</option>
                ))}
              </select>
              +
              <select
                aria-label="단축키 글자"
                value={letter}
                onChange={(event) => change({ shortcut: `${modifiers}+${event.target.value}` })}
                className={control}
              >
                {LETTERS.map((name) => (
                  <option key={name}>{name}</option>
                ))}
              </select>
            </Row>

            <Row label="테마" id="theme">
              <select
                id="theme"
                value={draft.theme}
                onChange={(event) => change({ theme: event.target.value as Theme })}
                className={control}
              >
                {THEMES.map(([value, name]) => (
                  <option key={value} value={value}>
                    {name}
                  </option>
                ))}
              </select>
            </Row>

            <Row label="보관 개수" id="max-items">
              <select
                id="max-items"
                value={draft.max_items}
                onChange={(event) => change({ max_items: Number(event.target.value) })}
                className={control}
              >
                {MAX_ITEMS.map((count) => (
                  <option key={count} value={count}>
                    {count.toLocaleString()}개
                  </option>
                ))}
              </select>
            </Row>

            <Row label="보관 기간" id="retention" note="고정한 항목은 계속 보관합니다.">
              <select
                id="retention"
                value={draft.retention_days}
                onChange={(event) => change({ retention_days: Number(event.target.value) })}
                className={control}
              >
                {RETENTION_DAYS.map((days) => (
                  <option key={days} value={days}>
                    {days}일
                  </option>
                ))}
              </select>
            </Row>

            <Row label="붙여넣기 대기" id="delay" note="붙여넣기가 빠지면 늘리세요.">
              <select
                id="delay"
                value={draft.paste_delay_ms}
                onChange={(event) => change({ paste_delay_ms: Number(event.target.value) })}
                className={control}
              >
                {PASTE_DELAYS.map(([value, name]) => (
                  <option key={value} value={value}>
                    {name}
                  </option>
                ))}
              </select>
            </Row>

            <Row label="자동 실행" id="autostart" note="Windows를 켤 때 함께 시작합니다.">
              <input
                id="autostart"
                type="checkbox"
                checked={draft.autostart}
                onChange={(event) => change({ autostart: event.target.checked })}
                className="my-1.5 size-4 accent-added-ink"
              />
            </Row>

            <Row label="저장하지 않을 앱" id="app" note="이미 저장한 기록은 남습니다.">
              <span className="flex w-full max-w-80 gap-2">
                <input
                  ref={entryRef}
                  id="app"
                  type="text"
                  list="source-apps"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="KeePass.exe"
                  value={entry}
                  onChange={(event) => {
                    forget();
                    setEntry(event.target.value);
                  }}
                  onKeyDown={(event) => {
                    if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
                    event.preventDefault();
                    addApp();
                  }}
                  className={`${control} min-w-0 grow select-text placeholder:text-muted`}
                />
                <datalist id="source-apps">
                  {sourceApps.map((app) => (
                    <option key={app} value={app} />
                  ))}
                </datalist>
                <button type="button" onClick={addApp} className={button}>
                  추가
                </button>
              </span>
              {draft.excluded_apps.length > 0 && (
                <ul className="flex w-full flex-wrap gap-1.5">
                  {draft.excluded_apps.map((app) => (
                    <li key={app} className="flex max-w-full items-center gap-1 rounded border border-line bg-card pl-2">
                      <span title={app} className="truncate">
                        {app}
                      </span>
                      <button
                        type="button"
                        aria-label={`${app} 빼기`}
                        onClick={() => {
                          change({ excluded_apps: draft.excluded_apps.filter((other) => other !== app) });
                          entryRef.current?.focus();
                        }}
                        className="rounded p-1 text-muted hover:text-ink"
                      >
                        <X aria-hidden size={14} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </Row>

            <Row label="기록" note="고정한 항목은 남습니다.">
              <button
                type="button"
                onClick={(event) => !isSecondClick(event) && run(clear)}
                onBlur={() => confirming === "clear" && forget()}
                className={`${button} text-removed-ink`}
              >
                {confirming === "clear" ? "정말 지우기" : "기록 모두 지우기"}
              </button>
            </Row>
          </>
        )}
      </div>

      <footer className="flex min-h-11 items-center gap-3 border-t border-line px-4 py-2">
        {/* Always there, because screen readers only follow changes inside a known element. */}
        <p role="status" className="min-w-0 text-xs">
          {message?.kind === "status" && message.text}
        </p>
        {message?.kind === "error" && (
          <p role="alert" className="min-w-0 text-xs text-removed-ink">
            {message.text}
          </p>
        )}
        <button
          type="submit"
          disabled={!draft}
          onClick={(event) => isSecondClick(event) && event.preventDefault()}
          className="ml-auto h-7 shrink-0 rounded bg-ink px-4 font-semibold text-ground disabled:opacity-50"
        >
          저장
        </button>
      </footer>
    </form>
  );
}
