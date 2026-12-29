import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { useClipboardStore } from "../store/useClipboardStore";

/** Keeps the store in step with the app. */
export function useTauriEvents() {
  useEffect(() => {
    const store = useClipboardStore.getState();
    const listening = Promise.all([
      listen("popup:shown", () => {
        store.reset();
        store.load();
      }),
      // The next opening must not start with what was shown last.
      listen("popup:hidden", store.reset),
      listen("clipboard:updated", store.load),
      listen<boolean>("watcher:pause-changed", (event) => {
        useClipboardStore.setState({ isPaused: event.payload });
      }),
    ]);
    let isStopped = false;
    listening.then(
      // Loading after the listeners are ready means that no copy can fall in between.
      () => {
        if (!isStopped) store.load();
      },
      (e) => useClipboardStore.setState({ message: { kind: "error", text: String(e) } }),
    );
    return () => {
      isStopped = true;
      listening.then(
        (stops) => stops.forEach((stop) => stop()),
        () => {},
      );
    };
  }, []);
}
