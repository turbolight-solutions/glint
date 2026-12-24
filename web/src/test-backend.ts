import { vi } from "vitest";
import { type Method, setBackend } from "./api";

/** Answers every call with what `handler` returns (or throws), in place of the Glint worker; returns the recorder. */
export function useBackend(handler: (method: Method, args: unknown[]) => unknown) {
  const call = vi.fn(async (method: Method, args: unknown[], _signal?: AbortSignal) => handler(method, args));
  setBackend({ call });
  return call;
}

/** jsdom has no modal dialogs: opening one sets `open`, and closing it fires `close`, at once. */
export function stubDialogs(): void {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  };
}
