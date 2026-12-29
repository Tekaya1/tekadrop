import type { ReactNode } from "react";
import { Bench } from "@/components/Bench";
import { LoadError, Origin } from "@/components/common";
import { TransferRow } from "@/components/TransferRow";
import { Button } from "@/components/ui";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { useApp } from "@/stores/app";

export function Overview() {
  const { t, bytes, when } = useI18n();
  const go = useApp((s) => s.go);
  const attempt = useApp((s) => s.attempt);
  const changed = useApp((s) => s.changed);
  const devices = useApp((s) => s.devices);
  const inbox = useEngine("inbox", () => engine.inbox({ query: "", kind: null, tag: null, favorites: false }));
  const clipboard = useEngine("clipboard", () => engine.clipboard(""));
  const transfers = useEngine("transfers", () => engine.transfers({ query: "", direction: null, status: null }));
  const totals = useEngine("transfers", engine.transferTotals);
  const storage = useEngine("storage", engine.storage);

  const hour = new Date().getHours();
  const greeting = t(hour >= 5 && hour < 12 ? "overview.morning" : hour >= 12 && hour < 18 ? "overview.afternoon" : "overview.evening");
  const failure = [inbox, clipboard, transfers, totals].find((q) => q.error);

  return (
    <>
      <h1 className="mb-6">{greeting}</h1>
      {failure?.error && <div className="mb-6"><LoadError code={failure.error} onRetry={failure.reload} /></div>}
      <Bench devices={devices} />

      <div className="mt-9 grid grid-cols-[1.35fr_1fr] gap-x-10 gap-y-9 max-[940px]:grid-cols-[minmax(0,1fr)]">
        <Block title={t("overview.inbox")} onAll={inbox.data?.length ? () => go("inbox") : undefined}>
          {inbox.data?.length === 0 && (
            <Hint text={t("overview.inboxEmpty")}>
              <Button variant="secondary" onClick={() => go("inbox")}>{t("overview.inboxWrite")}</Button>
            </Hint>
          )}
          {inbox.data?.slice(0, 4).map((item) => (
            <button key={item.id} type="button" onClick={() => go("inbox")} className={rowClass}>
              <Origin device={item.sourceDevice} />
              <span className="min-w-0 flex-1 truncate">{item.body}</span>
              <span className="shrink-0 text-faint">{when(item.createdAt)}</span>
            </button>
          ))}
        </Block>

        <Block title={t("overview.clipboard")} onAll={clipboard.data?.length ? () => go("clipboard") : undefined}>
          {clipboard.data?.length === 0 && (
            <Hint text={t("overview.clipboardEmpty")}>
              <Button
                variant="secondary"
                onClick={() => void attempt(async () => { await engine.saveClipboard(); changed("clipboard"); }, t("clipboard.saved"))}
              >
                {t("clipboard.save")}
              </Button>
            </Hint>
          )}
          {clipboard.data?.slice(0, 4).map((entry) => (
            <button
              key={entry.id}
              type="button"
              title={t("common.copy")}
              onClick={() => void attempt(() => engine.copyClipboard(entry.id), t("clipboard.copied"))}
              className={rowClass}
            >
              <Origin device={entry.sourceDevice} />
              {entry.preview && <img src={entry.preview} alt="" className="h-7 max-w-16 rounded object-contain" />}
              <span className="min-w-0 flex-1 truncate">{entry.preview ? t("clipboard.picture", { size: entry.body }) : entry.body}</span>
            </button>
          ))}
        </Block>

        <Block title={t("overview.transfers")} onAll={transfers.data?.length ? () => go("history") : undefined}>
          {transfers.data?.length === 0 && <Hint text={t("overview.transfersEmpty")} />}
          {transfers.data?.slice(0, 4).map((transfer) => <TransferRow key={transfer.id} transfer={transfer} />)}
        </Block>

        <Block title={t("overview.disk")}>
          {storage.error && <Hint text={t(`error.${storage.error}`)} />}
          {storage.data && (
            <div className="pt-2">
              <Meter used={1 - storage.data.disk.freeBytes / storage.data.disk.totalBytes} />
              <p className="mt-2.5">
                {t("overview.free", { free: bytes(storage.data.disk.freeBytes), total: bytes(storage.data.disk.totalBytes) })}
              </p>
              {totals.data && totals.data.completed > 0 && (
                <p className="text-dim">
                  {t("overview.moved", { sent: bytes(totals.data.sentBytes), received: bytes(totals.data.receivedBytes) })}
                </p>
              )}
            </div>
          )}
        </Block>
      </div>
    </>
  );
}

const rowClass = "-mx-3 flex h-10 w-[calc(100%+24px)] items-center gap-3 rounded-control px-3 text-left hover:bg-surface";

function Block({ title, onAll, children }: { title: string; onAll?: (() => void) | undefined; children: ReactNode }) {
  const { t } = useI18n();
  return (
    <section className="min-w-0">
      <div className="mb-1.5 flex h-7 items-center justify-between border-b border-line pb-2">
        <h2>{title}</h2>
        {onAll && (
          <button type="button" onClick={onAll} aria-label={`${t("common.seeAll")}: ${title}`} className="rounded text-dim hover:text-text">
            {t("common.seeAll")}
          </button>
        )}
      </div>
      {children}
    </section>
  );
}

function Hint({ text, children }: { text: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-3 pt-1.5">
      <p className="max-w-[46ch] text-dim">{text}</p>
      {children}
    </div>
  );
}

function Meter({ used }: { used: number }) {
  return (
    <div className="h-2 overflow-hidden rounded-full bg-line" aria-hidden>
      <div className="h-full rounded-full bg-tone" style={{ width: `${Math.max(1, Math.min(100, used * 100))}%` }} />
    </div>
  );
}
