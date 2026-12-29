import { Search } from "lucide-react";
import { Tooltip } from "radix-ui";
import { useEffect, useRef, type ComponentType } from "react";
import { CommandBar } from "@/components/CommandBar";
import { Dialogs } from "@/components/Dialogs";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { isEnded } from "@/components/LiveTransfers";
import { Logo } from "@/components/Logo";
import { PairDialog } from "@/components/PairDialog";
import { Toasts } from "@/components/Toasts";
import { cx } from "@/components/ui";
import { useI18n } from "@/hooks/useI18n";
import { Clipboard } from "@/pages/Clipboard";
import { Devices } from "@/pages/Devices";
import { History } from "@/pages/History";
import { Inbox } from "@/pages/Inbox";
import { Overview } from "@/pages/Overview";
import { Settings } from "@/pages/Settings";
import { Transfer } from "@/pages/Transfer";
import { useApp, type Page } from "@/stores/app";
import { NAV } from "./nav";

const PAGE: Record<Page, ComponentType> = {
  overview: Overview, transfer: Transfer, clipboard: Clipboard, inbox: Inbox, devices: Devices, history: History, settings: Settings,
};

export function AppLayout() {
  const page = useApp((s) => s.page);
  const dragging = useApp((s) => s.dragging);
  const main = useRef<HTMLElement>(null);
  const Current = PAGE[page];

  useEffect(() => {
    // Braces matter: Chromium's scrollTo returns a promise, and React would
    // take whatever an effect returns for its clean-up function.
    main.current?.scrollTo(0, 0);
  }, [page]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      const app = useApp.getState();
      // The physical key, because digits need Shift on French keyboards.
      const target = NAV[Number(/^Digit([1-9])$/.exec(e.code)?.[1]) - 1];
      if (e.key.toLowerCase() === "k") app.setCommandOpen(!app.commandOpen);
      else if (target) app.go(target.page);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <Tooltip.Provider delayDuration={500}>
      <div className="flex h-full phone:flex-col">
        <Sidebar />
        <TopBar />
        <main
          ref={main}
          className={cx(
            "min-w-0 flex-1 overflow-y-auto",
            dragging && page !== "overview" && page !== "transfer" && "outline-2 -outline-offset-4 outline-tone",
          )}
        >
          <div className="mx-auto max-w-[1000px] px-9 py-9 max-[820px]:px-6 phone:px-4 phone:pt-3 phone:pb-6">
            <ErrorBoundary key={page}>
              <Current />
            </ErrorBoundary>
          </div>
        </main>
        <BottomBar />
      </div>
      <CommandBar />
      <PairDialog />
      <Dialogs />
      <Toasts />
    </Tooltip.Provider>
  );
}

/** Phone: the two pages that do not fit into the bar at the bottom. */
function TopBar() {
  const { t } = useI18n();
  const page = useApp((s) => s.page);
  const go = useApp((s) => s.go);
  return (
    <header className="hidden h-14 shrink-0 items-center gap-2.5 bg-side pr-1.5 pl-4 phone:flex">
      <Logo size={24} />
      <span className="mr-auto font-bold tracking-[0.02em]">TekaDrop</span>
      {NAV.filter(({ page: p }) => p === "history" || p === "settings").map(({ page: target, icon: Icon }) => (
        <button
          key={target}
          type="button"
          aria-label={t(`nav.${target}`)}
          aria-current={page === target ? "page" : undefined}
          onClick={() => go(target)}
          className={cx("grid size-12 place-items-center rounded-control", page === target ? "text-tone-ink" : "text-dim")}
        >
          <Icon className="size-[21px]" aria-hidden />
        </button>
      ))}
    </header>
  );
}

function BottomBar() {
  const { t } = useI18n();
  const page = useApp((s) => s.page);
  const go = useApp((s) => s.go);
  const waiting = useApp((s) => s.outbox.length + s.live.filter((x) => !isEnded(x)).length);
  return (
    <nav aria-label={t("nav.label")} className="hidden h-16 shrink-0 bg-side px-1 phone:grid phone:grid-cols-5">
      {(["overview", "transfer", "inbox", "clipboard", "devices"] as const).map((target) => {
        const Icon = NAV.find((n) => n.page === target)?.icon;
        const on = page === target;
        return (
          <button
            key={target}
            type="button"
            aria-label={t(`nav.${target}`)}
            aria-current={on ? "page" : undefined}
            onClick={() => go(target)}
            className={cx("relative flex min-w-0 flex-col items-center justify-center gap-1 text-[11px] leading-none font-medium", on ? "text-text" : "text-faint")}
          >
            {Icon && <Icon className={cx("size-[22px]", on && "text-tone-ink")} aria-hidden />}
            <span className="max-w-full truncate px-0.5">{t(target === "inbox" ? "nav.inboxShort" : target === "clipboard" ? "nav.clipboardShort" : `nav.${target}`)}</span>
            {target === "transfer" && waiting > 0 && (
              <span className="absolute top-1.5 left-1/2 ml-2 min-w-4.5 rounded-full bg-tone px-1 text-center text-[11px] leading-[18px] font-semibold text-ink">{waiting}</span>
            )}
          </button>
        );
      })}
    </nav>
  );
}

function Sidebar() {
  const { t } = useI18n();
  const page = useApp((s) => s.page);
  const go = useApp((s) => s.go);
  const setCommandOpen = useApp((s) => s.setCommandOpen);
  const name = useApp((s) => s.info?.settings.deviceName);
  const waiting = useApp((s) => s.outbox.length + s.live.filter((x) => !isEnded(x)).length);
  return (
    <aside className="flex w-60 shrink-0 flex-col bg-side p-3 max-[820px]:w-16 phone:hidden">
      <div className="flex h-12 items-center gap-2.5 px-2 max-[820px]:justify-center max-[820px]:px-0">
        <Logo />
        <span className="text-[17px] font-bold tracking-[0.02em] max-[820px]:hidden">TekaDrop</span>
      </div>
      <button
        type="button"
        onClick={() => setCommandOpen(true)}
        aria-label={t("nav.command")}
        className="mt-3 mb-4 flex h-9 items-center gap-2.5 rounded-control border border-line px-2.5 text-faint hover:text-text max-[820px]:justify-center"
      >
        <Search className="size-4 shrink-0" aria-hidden />
        <span className="truncate max-[820px]:hidden">{t("nav.command")}</span>
        <kbd className="ml-auto shrink-0 font-sans text-xs max-[820px]:hidden">Ctrl K</kbd>
      </button>
      <nav aria-label={t("nav.label")} className="flex flex-col gap-0.5">
        {NAV.map(({ page: target, icon: Icon }) => {
          const on = page === target;
          return (
            <button
              key={target}
              type="button"
              aria-current={on ? "page" : undefined}
              aria-label={t(`nav.${target}`)}
              title={t(`nav.${target}`)}
              onClick={() => go(target)}
              className={cx(
                "relative flex h-10 items-center gap-3 rounded-control px-3 font-medium transition-colors duration-100 max-[820px]:justify-center max-[820px]:px-0",
                on ? "bg-surface text-text" : "text-dim hover:bg-surface/60 hover:text-text",
              )}
            >
              <Icon className={cx("size-[18px] shrink-0", on && "text-tone-ink")} aria-hidden />
              <span className="truncate max-[820px]:hidden">{t(`nav.${target}`)}</span>
              {target === "transfer" && waiting > 0 && (
                <span className="ml-auto min-w-5 rounded-full bg-tone px-1.5 text-center text-xs leading-5 font-semibold text-ink max-[820px]:absolute max-[820px]:top-0 max-[820px]:right-0">
                  {waiting}
                </span>
              )}
            </button>
          );
        })}
      </nav>
      <button
        type="button"
        onClick={() => go("devices")}
        title={name}
        className="mt-auto flex h-12 items-center gap-3 rounded-control px-3 text-left hover:bg-surface/60 max-[820px]:justify-center max-[820px]:px-0"
      >
        <span className="size-3 shrink-0 rounded-full bg-tone" />
        <span className="min-w-0 max-[820px]:hidden">
          <span className="block truncate leading-tight font-medium">{name}</span>
          <span className="block text-xs text-faint">{t("devices.this")}</span>
        </span>
      </button>
    </aside>
  );
}
