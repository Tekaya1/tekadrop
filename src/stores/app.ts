import { create } from "zustand";
import { translator, type I18n } from "@/i18n";
import { engine, errorCode, onEngine } from "@/services/engine";
import type { AppInfo, Device, LiveTransfer, OutboxEntry, SettingsPatch, Theme } from "@/types";

export const PAGES = ["overview", "transfer", "clipboard", "inbox", "devices", "history", "settings"] as const;
export type Page = (typeof PAGES)[number];

/** Data a page can show. Changing it reloads every view that uses it. */
export type Topic = "inbox" | "clipboard" | "transfers" | "nearby" | "pairing" | "storage";

export interface Toast { id: number; text: string; failed: boolean }

interface AppState {
  info: AppInfo | null;
  failed: boolean;
  i18n: I18n;
  page: Page;
  commandOpen: boolean;
  /** Search handed to the inbox by the command bar. */
  inboxQuery: string;
  dragging: boolean;
  outbox: OutboxEntry[];
  devices: Device[];
  /** Transfers of this session. */
  live: LiveTransfer[];
  pairingOpen: boolean;
  /** Link to pair with as soon as the pairing window is open. */
  pairLink: string | null;
  /** Text handed to the inbox by another app. */
  draft: string;
  closeAsked: boolean;
  toasts: Toast[];
  versions: Record<Topic, number>;

  load: () => Promise<void>;
  go: (page: Page) => void;
  setCommandOpen: (open: boolean) => void;
  setInboxQuery: (query: string) => void;
  patchSettings: (patch: SettingsPatch) => Promise<boolean>;
  changed: (topic: Topic) => void;
  notify: (text: string, failed?: boolean) => void;
  dismiss: (id: number) => void;
  setPairingOpen: (open: boolean) => void;
  /** Runs an action and explains a failure. True when it worked. */
  attempt: (action: () => Promise<unknown>, success?: string) => Promise<boolean>;
}

let nextToast = 1;

export const useApp = create<AppState>()((set, get) => ({
  info: null,
  failed: false,
  i18n: translator("en"),
  page: "overview",
  commandOpen: false,
  inboxQuery: "",
  dragging: false,
  outbox: [],
  devices: [],
  live: [],
  pairingOpen: false,
  pairLink: null,
  draft: "",
  closeAsked: false,
  toasts: [],
  versions: { inbox: 0, clipboard: 0, transfers: 0, nearby: 0, pairing: 0, storage: 0 },

  async load() {
    try {
      const [info, outbox] = await Promise.all([engine.appInfo(), engine.outbox()]);
      applyLook(info);
      set({ info, outbox, failed: false, i18n: translator(info.settings.language) });
    } catch (error) {
      console.error("start failed:", errorCode(error));
      set({ failed: true });
    }
  },
  go: (page) => set({ page, commandOpen: false }),
  setCommandOpen: (commandOpen) => set({ commandOpen }),
  setPairingOpen: (pairingOpen) => set({ pairingOpen }),
  setInboxQuery: (inboxQuery) => set({ inboxQuery }),
  patchSettings: (patch) =>
    get().attempt(async () => {
      const settings = await engine.updateSettings(patch);
      const info = get().info;
      if (!info) return;
      const next = { ...info, settings };
      applyLook(next);
      set({ info: next, i18n: patch.language ? translator(settings.language) : get().i18n });
    }),
  changed: (topic) =>
    set(({ versions }) => {
      const next = { ...versions, [topic]: versions[topic] + 1 };
      if (topic !== "nearby" && topic !== "pairing" && topic !== "storage") next.storage++;
      return { versions: next };
    }),
  notify(text, failed = false) {
    const id = nextToast++;
    set(({ toasts }) => ({ toasts: [...toasts.slice(-2), { id, text, failed }] }));
    setTimeout(() => get().dismiss(id), failed ? 8000 : 2600);
  },
  dismiss: (id) => set(({ toasts }) => ({ toasts: toasts.filter((t) => t.id !== id) })),
  async attempt(action, success) {
    try {
      await action();
      if (success) get().notify(success);
      return true;
    } catch (error) {
      get().notify(get().i18n.t(`error.${errorCode(error)}`), true);
      return false;
    }
  },
}));

const prefersLight = window.matchMedia("(prefers-color-scheme: light)");

export function isLight(theme: Theme): boolean {
  return theme === "light" || (theme === "system" && prefersLight.matches);
}

function applyLook({ settings }: AppInfo) {
  const root = document.documentElement;
  root.dataset.theme = isLight(settings.theme) ? "light" : "dark";
  root.dataset.tone = settings.deviceColor;
  root.lang = settings.language;
}

/** Connects the store to the engine and the system. Returns the clean-up. */
/**
 * Fetches the newest state after an event. While one answer is on its way,
 * further events only mean "once more", so a burst never piles up.
 */
function follow<T>(fetch: () => Promise<T>, store: (value: T) => void): () => void {
  let busy = false;
  let again = false;
  const run = () => {
    if (busy) {
      again = true;
      return;
    }
    busy = true;
    fetch()
      .then(store, (error: unknown) => {
        const { notify, i18n } = useApp.getState();
        notify(i18n.t(`error.${errorCode(error)}`), true);
      })
      .finally(() => {
        busy = false;
        if (again) {
          again = false;
          run();
        }
      });
  };
  return run;
}
const outbox = follow(engine.outbox, (outbox) => useApp.setState({ outbox }));
const devices = follow(engine.devices, (devices) => useApp.setState({ devices }));
const live = follow(engine.liveTransfers, (live) => useApp.setState({ live }));

export function connectApp(): () => void {
  const onSystemTheme = () => {
    const { info } = useApp.getState();
    if (info) applyLook(info);
  };
  prefersLight.addEventListener("change", onSystemTheme);
  const stops = [
    onEngine("dragging", (dragging) => useApp.setState({ dragging })),
    onEngine("files-dropped", () => useApp.getState().go("transfer")),
    onEngine("outbox-changed", outbox),
    onEngine("devices-changed", devices),
    onEngine("transfers-changed", live),
    onEngine("transfer-finished", () => useApp.getState().changed("transfers")),
    onEngine("nearby-changed", () => useApp.getState().changed("nearby")),
    onEngine("pairing-changed", () => useApp.getState().changed("pairing")),
    onEngine("clipboard-changed", () => useApp.getState().changed("clipboard")),
    onEngine("inbox-changed", () => useApp.getState().changed("inbox")),
    onEngine("settings-changed", () => void useApp.getState().load()),
    onEngine("clipboard-held", () => {
      const { notify, i18n } = useApp.getState();
      notify(i18n.t("clipboard.held"), true);
    }),
    onEngine("shared-text", (draft) => useApp.setState({ draft, page: "inbox" })),
    onEngine("pair-link", (pairLink) => useApp.setState({ pairLink, pairingOpen: true })),
    onEngine("open-page", (page) => {
      const known = PAGES.find((p) => p === page);
      if (known) useApp.getState().go(known);
    }),
    onEngine("close-asked", () => useApp.setState({ closeAsked: true })),
  ];
  window.__tekadropBack = () => {
    if (document.querySelector("[role=dialog], [role=menu], [role=listbox]")) {
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      return true;
    }
    // A question needs an answer; the button does not give one.
    if (document.querySelector("[role=alertdialog]")) return true;
    const { page, go } = useApp.getState();
    if (page === "overview") return false;
    go("overview");
    return true;
  };
  void useApp.getState().load();
  // Without the network part the pages that need it explain why.
  engine.network().then(
    ({ running }) => {
      if (!running) return;
      devices();
      live();
    },
    () => undefined,
  );
  return () => {
    prefersLight.removeEventListener("change", onSystemTheme);
    stops.forEach((stop) => stop());
  };
}
