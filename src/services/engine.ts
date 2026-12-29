// The only file that talks to Rust. Pages call these functions, never invoke().
import { invoke, listen } from "./transport";
import {
  ERROR_CODES,
  type AppInfo, type ClipboardEntry, type Device, type DevicePatch, type ErrorCode, type ExportFormat, type InboxFilter,
  type InboxItem, type LiveTransfer, type Nearby, type NetworkStatus, type OutboxEntry, type Pairing, type Settings, type SettingsPatch, type Storage, type TagCount,
  type Transfer, type TransferFilter, type TransferTotals,
} from "@/types";

export const engine = {
  appInfo: () => invoke<AppInfo>("app_info"),
  updateSettings: (patch: SettingsPatch) => invoke<Settings>("settings_update", { patch }),
  chooseDownloadDir: () => invoke<boolean>("download_dir_choose"),
  openDownloadDir: () => invoke<void>("download_dir_open"),
  openDataDir: () => invoke<void>("data_dir_open"),
  storage: () => invoke<Storage>("storage"),
  autostart: () => invoke<boolean>("autostart_get"),
  setAutostart: (enabled: boolean) => invoke<void>("autostart_set", { enabled }),

  devices: () => invoke<Device[]>("devices_list"),
  updateDevice: (id: string, patch: DevicePatch) => invoke<void>("device_update", { id, patch }),
  retryDevice: (id: string) => invoke<void>("device_retry", { id }),
  forgetDevice: (id: string) => invoke<void>("device_forget", { id }),
  network: () => invoke<NetworkStatus>("network_status"),
  nearby: () => invoke<Nearby[]>("nearby_list"),
  pairing: () => invoke<Pairing | null>("pairing_get"),
  openPairing: () => invoke<void>("pairing_open"),
  closePairing: () => invoke<void>("pairing_close"),
  decidePairing: (accept: boolean) => invoke<void>("pairing_decide", { accept }),
  pairNearby: (id: string) => invoke<void>("pair_nearby", { id }),
  pairManually: (text: string) => invoke<void>("pair_manually", { text }),
  copyPairingLink: () => invoke<void>("pairing_copy_link"),

  saveClipboard: () => invoke<ClipboardEntry>("clipboard_save_current"),
  clipboard: (query: string) => invoke<ClipboardEntry[]>("clipboard_list", { query }),
  copyClipboard: (id: string) => invoke<void>("clipboard_copy", { id }),
  pinClipboard: (id: string, pinned: boolean) => invoke<void>("clipboard_pin", { id, pinned }),
  deleteClipboard: (id: string) => invoke<void>("clipboard_delete", { id }),
  sendClipboard: (id: string, device: string) => invoke<void>("clipboard_send", { id, device }),
  clearClipboard: () => invoke<number>("clipboard_clear"),

  addInbox: (body: string, snippet: boolean, tags: string[]) => invoke<InboxItem>("inbox_add", { body, snippet, tags }),
  updateInbox: (id: string, body: string, tags: string[]) => invoke<void>("inbox_update", { id, body, tags }),
  inbox: (filter: InboxFilter) => invoke<InboxItem[]>("inbox_list", { filter }),
  inboxTags: () => invoke<TagCount[]>("inbox_tags"),
  favoriteInbox: (id: string, favorite: boolean) => invoke<void>("inbox_favorite", { id, favorite }),
  deleteInbox: (id: string) => invoke<void>("inbox_delete", { id }),
  sendInbox: (id: string, devices: string[]) => invoke<void>("inbox_send", { id, devices }),
  clearInbox: () => invoke<number>("inbox_clear"),
  copyInbox: (id: string) => invoke<void>("inbox_copy", { id }),
  openInboxLink: (id: string) => invoke<void>("inbox_open", { id }),
  exportInbox: (format: ExportFormat) => invoke<boolean>("inbox_export", { format }),

  outbox: () => invoke<OutboxEntry[]>("outbox_list"),
  pickFiles: () => invoke<boolean>("outbox_pick", { folders: false }),
  pickFolders: () => invoke<boolean>("outbox_pick", { folders: true }),
  removeOutbox: (id: string) => invoke<void>("outbox_remove", { id }),
  clearOutbox: () => invoke<void>("outbox_clear"),

  send: (device: string) => invoke<string>("transfer_send", { device }),
  liveTransfers: () => invoke<LiveTransfer[]>("transfer_live"),
  answerTransfer: (id: string, accept: boolean) => invoke<void>("transfer_answer", { id, accept }),
  pauseTransfer: (id: string, paused: boolean) => invoke<void>("transfer_pause", { id, paused }),
  cancelTransfer: (id: string) => invoke<void>("transfer_cancel", { id }),
  dismissTransfer: (id: string) => invoke<void>("transfer_dismiss", { id }),
  showTransfer: (id: string) => invoke<void>("transfer_show", { id }),
  clearTransfers: () => invoke<number>("transfers_clear"),
  quit: () => invoke<void>("app_quit"),
  askQuit: () => invoke<void>("app_ask_quit"),

  transfers: (filter: TransferFilter) => invoke<Transfer[]>("transfers_list", { filter }),
  transferTotals: () => invoke<TransferTotals>("transfer_totals"),
};

interface EngineEvents {
  "outbox-changed": null;
  "files-dropped": null;
  dragging: boolean;
  "devices-changed": null;
  "nearby-changed": null;
  "pairing-changed": null;
  "transfers-changed": null;
  "transfer-finished": LiveTransfer;
  "close-asked": null;
  "clipboard-changed": null;
  "clipboard-held": null;
  "inbox-changed": null;
  "settings-changed": null;
  /** Phone only: text from the share button, a pairing link, a page to open. */
  "shared-text": string;
  "pair-link": string;
  "open-page": string;
}

/** Subscribes to an engine event. Returns the function that stops it. */
export function onEngine<K extends keyof EngineEvents>(name: K, handler: (payload: EngineEvents[K]) => void): () => void {
  return listen<EngineEvents[K]>(name, handler);
}

/** Every failure becomes one of the known codes, so it can be explained. */
export function errorCode(error: unknown): ErrorCode {
  const code = typeof error === "object" && error !== null && "code" in error ? error.code : undefined;
  return knownError(typeof code === "string" ? code : null);
}

/** A code that came as text, for example in a transfer. */
export function knownError(code: string | null): ErrorCode {
  return ERROR_CODES.find((known) => known === code) ?? "system";
}
