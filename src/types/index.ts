// Mirrors of the Rust types that cross into the interface.

export const DEVICE_COLORS = ["apricot", "lemon", "mint", "sky", "lilac", "rose"] as const;
export type DeviceColor = (typeof DEVICE_COLORS)[number];
export type Theme = "dark" | "light" | "system";
export type Language = "en" | "fr";

export interface Settings {
  deviceId: string;
  deviceName: string;
  deviceColor: DeviceColor;
  theme: Theme;
  language: Language;
  downloadDir: string | null;
  clipboardKeep: number;
  welcomed: boolean;
  discoverable: boolean;
  notifications: boolean;
  clipboardSync: boolean;
  clipboardRecord: boolean;
  background: boolean;
  backgroundTold: boolean;
}
export type SettingsPatch = Partial<Omit<Settings, "deviceId" | "downloadDir">>;

export interface AppInfo {
  version: string;
  settings: Settings;
  system: { os: string; hostName: string; addresses: string[] };
  downloadDir: string;
}
export interface Storage {
  disk: { freeBytes: number; totalBytes: number };
  databaseBytes: number;
}
export interface Device {
  /** Fingerprint of its public key. */
  id: string;
  name: string;
  os: string;
  color: DeviceColor;
  allowFiles: boolean;
  autoAccept: boolean;
  allowClipboard: boolean;
  allowInbox: boolean;
  paused: boolean;
  pairedAt: number;
  lastSeenAt: number | null;
  online: boolean;
  address: string | null;
  latency: number | null;
  forgotUs: boolean;
  clipboardRefused: boolean;
  outdated: boolean;
}
export type DevicePatch = Partial<Pick<Device, "name" | "allowFiles" | "autoAccept" | "allowClipboard" | "allowInbox" | "paused">>;
export interface Nearby { id: string; name: string; os: string; color: DeviceColor }
export interface NetworkStatus { running: boolean; discovery: boolean; port: number }

export type PairingStep =
  | { step: "connecting" }
  | { step: "confirm"; digits: string | null }
  | { step: "waiting"; digits: string | null }
  | { step: "done" }
  | { step: "failed"; error: string };
export interface Pairing {
  link: { text: string; qr: boolean[]; secondsLeft: number } | null;
  peer: { name: string; os: string; color: DeviceColor } | null;
  step: PairingStep | null;
}

export type LiveState =
  | "preparing" | "queued" | "asking" | "waiting" | "running" | "paused" | "completed" | "failed" | "cancelled";
export interface LiveTransfer {
  id: string;
  direction: Direction;
  peerId: string;
  peerName: string;
  name: string;
  /** Files and folders chosen; `name` is the first. */
  roots: number;
  files: number;
  bytes: number;
  done: number;
  speed: number;
  secondsLeft: number | null;
  state: LiveState;
  pausedHere: boolean;
  error: string | null;
}

export type InboxKind = "note" | "link" | "snippet" | "file";
export interface InboxItem {
  id: string;
  kind: InboxKind;
  body: string;
  favorite: boolean;
  tags: string[];
  sourceDevice: string | null;
  transferId: string | null;
  deliveries: { deviceId: string; state: "waiting" | "delivered" | "refused" }[];
  createdAt: number;
  updatedAt: number;
}
export interface InboxFilter {
  query: string;
  kind: InboxKind | null;
  tag: string | null;
  favorites: boolean;
}
export interface TagCount { tag: string; count: number }
export type ExportFormat = "markdown" | "json";

export interface ClipboardEntry {
  id: string;
  /** For a picture: its size in pixels. */
  body: string;
  /** A small copy of a picture; null for text. */
  preview: string | null;
  pinned: boolean;
  sourceDevice: string | null;
  createdAt: number;
}

export interface OutboxEntry {
  id: string;
  name: string;
  isFolder: boolean;
  files: number;
  bytes: number;
  skipped: number;
  state: "measuring" | "ready" | "unreadable";
}

export type Direction = "sent" | "received";
export type TransferStatus = "running" | "paused" | "completed" | "failed" | "cancelled";
export type Verification = "pending" | "verified" | "mismatch";
export interface Transfer {
  id: string;
  direction: Direction;
  sourceName: string;
  destinationName: string;
  itemName: string;
  rootCount: number;
  fileCount: number;
  totalBytes: number;
  status: TransferStatus;
  verification: Verification;
  startedAt: number;
  finishedAt: number | null;
  error: string | null;
}
export interface TransferFilter {
  query: string;
  direction: Direction | null;
  status: TransferStatus | null;
}
export interface TransferTotals { sentBytes: number; receivedBytes: number; completed: number }

export const ERROR_CODES = [
  "database", "file", "notFound", "empty", "tooLong", "invalid", "folderNotWritable", "clipboard", "system",
  "network", "protocol", "unreachable", "notTrusted", "pairNotReady", "pairBusy", "pairBadLink", "pairDeclined",
  "cancelled", "diskFull", "peerDiskFull", "notAllowed", "declined", "busy", "mismatch", "changed", "interrupted", "peerOld", "pictureLarge",
] as const;
export type ErrorCode = (typeof ERROR_CODES)[number];
