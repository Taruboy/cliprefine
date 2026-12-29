import { useEffect, type RefObject } from "react";
import { useClipboardStore } from "../store/useClipboardStore";
import type { Filter } from "../types/ipc";

// In the order of Ctrl+1 to Ctrl+6.
export const FILTERS: Filter[] = ["all", "url", "code_json", "color", "image", "pinned"];

interface Shortcut {
  run: () => void;
  // Goes on while the key is held. Everything else happens once per press.
  repeats?: boolean;
}

/** Letters are compared by `code`, because `key` is a Korean letter in Korean input mode. */
function findShortcut(event: KeyboardEvent, input: HTMLInputElement | null): Shortcut | null {
  const store = useClipboardStore.getState();
  if (event.metaKey) return null;
  const held = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift"];
  const modifiers = held.filter(Boolean).join("+");
  const digit = Number(/^Digit([1-9])$/.exec(event.code)?.[1]);

  if (event.key === "Enter") {
    if (modifiers === "Shift") return { run: () => store.paste({ type: "SmartDefault" }) };
    if (modifiers === "Ctrl") return { run: () => store.paste({ type: "PlainText" }) };
    if (modifiers !== "") return null;
    return { run: () => (store.paletteIndex === null ? store.paste({ type: "Raw" }) : store.runPalette()) };
  }
  if (modifiers === "Alt" && digit) {
    return { run: () => store.paste({ type: "Raw" }, digit - 1) };
  }
  if (modifiers === "Ctrl") {
    const filter = FILTERS[digit - 1];
    if (filter) return { run: () => store.setFilter(filter) };
    switch (event.code) {
      case "KeyN":
        return { run: () => store.move(1), repeats: true };
      case "KeyP":
        return { run: () => store.move(-1), repeats: true };
      case "KeyC":
        return hasSelectedText(input) ? null : { run: () => store.paste({ type: "CopyOnly" }) };
      case "KeyK":
        return { run: store.togglePalette };
      case "Backslash":
        return { run: store.toggleCompact };
      case "KeyD":
        return { run: store.togglePin };
      case "KeyR":
        return { run: store.toggleReveal };
      case "Comma":
        return { run: store.openSettings };
    }
  }
  if (modifiers !== "") return null;
  switch (event.key) {
    case "ArrowDown":
      return { run: () => store.move(1), repeats: true };
    case "ArrowUp":
      return { run: () => store.move(-1), repeats: true };
    case "Tab":
      return { run: store.togglePalette };
    case "Delete":
      return input && (input.selectionStart ?? 0) < input.value.length ? null : { run: store.remove };
    case "Escape":
      return { run: store.escape };
  }
  return null;
}

/** In the search box, or in the preview. */
function hasSelectedText(input: HTMLInputElement | null) {
  if (input && document.activeElement === input) return input.selectionStart !== input.selectionEnd;
  return Boolean(getSelection()?.toString());
}

/** Turns keys into actions, wherever the focus is. */
export function useKeyboardNav(inputRef: RefObject<HTMLInputElement | null>) {
  useEffect(() => {
    const showNumbers = (showsNumbers: boolean) => useClipboardStore.setState({ showsNumbers });

    function onKeyDown(event: KeyboardEvent) {
      if (event.key === "Alt") {
        // Windows would move the focus to the window's menu.
        event.preventDefault();
        showNumbers(true);
        return;
      }
      // Windows sends the key again after it has finished the syllable.
      if (event.isComposing || event.key === "Process") return;
      const input = inputRef.current;
      const shortcut = findShortcut(event, input);
      if (shortcut) {
        event.preventDefault();
        if (!event.repeat || shortcut.repeats) shortcut.run();
      } else if (event.key.length === 1 && !event.ctrlKey && !event.altKey && !event.metaKey) {
        input?.focus();
      }
    }

    function onKeyUp(event: KeyboardEvent) {
      if (event.key !== "Alt") return;
      event.preventDefault();
      showNumbers(false);
    }

    // A plain copy would leave the secret in the history of Windows and, unmasked, in this one.
    function onCopy(event: ClipboardEvent) {
      const text = getSelection()?.toString();
      const { isRevealed, copySecret } = useClipboardStore.getState();
      if (!isRevealed || !text || document.activeElement === inputRef.current) return;
      event.preventDefault();
      copySecret(text);
    }

    const onBlur = () => showNumbers(false);
    // The popup is ready for typing whenever it opens.
    const onFocus = () => inputRef.current?.focus();
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("copy", onCopy);
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("copy", onCopy);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
    };
  }, [inputRef]);
}
