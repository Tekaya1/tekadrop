// How the interface reaches the engine: through Tauri on a computer, through
// the app on a phone. Everything above this file is the same on both.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";

/** Provided by the Android app. */
interface PhoneApp {
  call: (message: string) => void;
}
declare global {
  interface Window {
    TekaDropPhone?: PhoneApp;
    /** The app delivers answers and events here. */
    __tekadrop?: (message: PhoneMessage) => void;
    /** The back button. False: nothing to go back from. */
    __tekadropBack?: () => boolean;
  }
}
type PhoneMessage =
  | { id: number; ok: unknown }
  | { id: number; error: unknown }
  | { event: string; payload: unknown };

const phone = typeof window === "undefined" ? undefined : window.TekaDropPhone;
export const isPhone = phone !== undefined;

const waiting = new Map<number, { resolve: (value: unknown) => void; reject: (error: unknown) => void }>();
const listeners = new Map<string, Set<(payload: unknown) => void>>();
let nextId = 1;

if (phone)
  window.__tekadrop = (message) => {
    if ("event" in message) {
      listeners.get(message.event)?.forEach((handler) => handler(message.payload));
      return;
    }
    const call = waiting.get(message.id);
    waiting.delete(message.id);
    if ("error" in message) call?.reject(message.error);
    else call?.resolve(message.ok);
  };

export function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (!phone) return tauriInvoke<T>(cmd, args);
  return new Promise<T>((resolve, reject) => {
    const id = nextId++;
    waiting.set(id, { resolve: (value) => resolve(value as T), reject });
    phone.call(JSON.stringify({ id, cmd, args }));
  });
}

/** Returns the function that stops listening. */
export function listen<T>(event: string, handler: (payload: T) => void): () => void {
  if (!phone) {
    const stop = tauriListen<T>(event, (e) => handler(e.payload));
    return () => void stop.then((unlisten) => unlisten());
  }
  const entry = (payload: unknown) => handler(payload as T);
  const all = listeners.get(event) ?? new Set();
  listeners.set(event, all.add(entry));
  return () => void all.delete(entry);
}
