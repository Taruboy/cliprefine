// The app's own popup, with samples in place of the clipboard history.
import { createRoot } from "react-dom/client";
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import App from "../src/App";
import type { PasteMode } from "../src/types/ipc";
import samples from "./demo-data.json";
import "./popup.css";

export type SampleName = keyof typeof samples;

export interface PopupDemo {
  /** The first sample is the newest one. */
  open(names: SampleName[]): void;
  /** Such as `Shift+Enter`, `Tab` or `Ctrl+R`. */
  press(keys: string): void;
  type(query: string): void;
}

declare global {
  interface Window {
    popupDemo?: PopupDemo;
  }
}

const MINUTE = 60_000;

/** Tells the page around the popup what happened, on its frame. */
function tell(name: "popup-ready" | "popup-paste" | "popup-hide", detail?: string) {
  window.frameElement?.dispatchEvent(new CustomEvent(name, { detail }));
}

let history: SampleName[] = [];

const byId = (id: unknown) => Object.values(samples).find(({ item }) => item.id === id) ?? samples.url;

function pasted(id: unknown, mode: PasteMode) {
  const { text, preview, results } = byId(id);
  if (mode.type === "SmartDefault") return preview.default_refined_text ?? text;
  if (mode.type === "Action") return (results as Record<string, string>)[mode.action_id] ?? text;
  return text;
}

mockIPC(
  (command, payload) => {
    const args = (payload ?? {}) as Record<string, unknown>;
    switch (command) {
      case "query_history":
        return history
          .map((name, index) => ({ ...samples[name].item, last_used_at: Date.now() - (index * 7 + 1) * MINUTE }))
          .filter(({ id }) => byId(id).text.includes(String(args.text)));
      case "get_item_preview":
        return args.reveal ? byId(args.id).revealed : byId(args.id).preview;
      case "execute_paste":
        tell("popup-paste", pasted(args.id, args.mode as PasteMode));
        return "pasted";
      case "hide_popup":
        tell("popup-hide");
        return null;
      case "get_compact":
        return false;
      default:
        return null;
    }
  },
  { shouldMockEvents: true },
);

// Both would also move the page around the popup, away from what the visitor is reading.
HTMLElement.prototype.focus = () => {};
Element.prototype.scrollIntoView = () => {};

function press(keys: string) {
  const parts = keys.split("+");
  const key = parts.pop() ?? "";
  const event = new KeyboardEvent("keydown", {
    key: key.length === 1 ? key.toLowerCase() : key,
    code: key.length === 1 ? `Key${key}` : key,
    ctrlKey: parts.includes("Ctrl"),
    altKey: parts.includes("Alt"),
    shiftKey: parts.includes("Shift"),
    bubbles: true,
    cancelable: true,
  });
  (document.querySelector("input") ?? document.body).dispatchEvent(event);
}

function type(query: string) {
  const input = document.querySelector("input");
  // React only notices a change that goes through the browser's own setter.
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, query);
  input?.dispatchEvent(new Event("input", { bubbles: true }));
}

window.popupDemo = {
  open(names) {
    history = names;
    emit("popup:shown");
  },
  press,
  type,
};

createRoot(document.getElementById("root") as HTMLElement).render(<App />);
tell("popup-ready");
