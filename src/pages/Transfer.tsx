import { File, FilePlus, Folder, FolderPlus, Send, X } from "lucide-react";
import { useState } from "react";
import { PageHeader } from "@/components/common";
import { DeviceDot, DeviceState } from "@/components/DeviceState";
import { LiveTransfers } from "@/components/LiveTransfers";
import { Button, cx, IconButton } from "@/components/ui";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";
import type { OutboxEntry } from "@/types";

export function Transfer() {
  const { t, n, bytes } = useI18n();
  const outbox = useApp((s) => s.outbox);
  const dragging = useApp((s) => s.dragging);
  const attempt = useApp((s) => s.attempt);
  const files = outbox.reduce((sum, e) => sum + e.files, 0);
  const size = outbox.reduce((sum, e) => sum + e.bytes, 0);

  return (
    <>
      <PageHeader title={t("nav.transfer")} body={t(isPhone ? "phone.transferBody" : "transfer.body")} />
      <LiveTransfers />
      <div className="grid grid-cols-[1fr_280px] items-start gap-6 max-[940px]:grid-cols-1">
        <div className="min-w-0">
          <div
            className={cx(
              "flex flex-col items-center justify-center rounded-panel border-2 border-dashed text-center transition-colors duration-150",
              outbox.length ? "py-6" : "py-16 phone:py-9",
              dragging ? "border-tone bg-surface" : "border-line",
            )}
          >
            <p className="text-lg font-semibold">{t(dragging ? "overview.drop" : isPhone ? "phone.choose" : "transfer.drop")}</p>
            <p className="mb-4 px-4 text-dim">{t(isPhone ? "phone.chooseHint" : "transfer.or")}</p>
            <div className="flex flex-wrap justify-center gap-2 px-4">
              <Button onClick={() => void attempt(engine.pickFiles)}><FilePlus />{t("transfer.files")}</Button>
              <Button variant="secondary" onClick={() => void attempt(engine.pickFolders)}><FolderPlus />{t(isPhone ? "phone.folder" : "transfer.folder")}</Button>
            </div>
          </div>

          {outbox.length > 0 && (
            <section className="mt-7">
              <div className="mb-2 flex items-center gap-3">
                <h2>{t("transfer.selection")}</h2>
                <span className="text-dim">{n("common.files", files)}, {bytes(size)}</span>
                <Button variant="quiet" className="ml-auto" onClick={() => void attempt(engine.clearOutbox)}>{t("transfer.clear")}</Button>
              </div>
              <ul className="overflow-hidden rounded-list bg-surface">
                {outbox.map((entry) => <Row key={entry.id} entry={entry} />)}
              </ul>
            </section>
          )}
        </div>

        <SendTo />
      </div>
    </>
  );
}

function SendTo() {
  const { t } = useI18n();
  const outbox = useApp((s) => s.outbox);
  const devices = useApp((s) => s.devices);
  const attempt = useApp((s) => s.attempt);
  const setPairingOpen = useApp((s) => s.setPairingOpen);
  const [picked, setPicked] = useState<string | null>(null);
  const usable = devices.filter((d) => !d.paused && !d.forgotUs);
  const target = usable.find((d) => d.id === picked) ?? usable.find((d) => d.online) ?? usable[0];
  const ready = outbox.some((e) => e.state === "ready") && !outbox.some((e) => e.state === "measuring");

  return (
    <aside className="rounded-panel bg-surface p-5">
      <h2 className="mb-3">{t("transfer.to")}</h2>
      {usable.length === 0 ? (
        <>
          <p className="mb-4 text-dim">{t("transfer.noDeviceBody")}</p>
          <Button className="w-full" onClick={() => setPairingOpen(true)}>{t("devices.pair")}</Button>
        </>
      ) : (
        <>
          <div role="radiogroup" aria-label={t("transfer.to")} className="flex flex-col gap-1.5">
            {usable.map((d) => (
              <button
                key={d.id}
                type="button"
                role="radio"
                aria-checked={d === target}
                data-tone={d.color}
                onClick={() => setPicked(d.id)}
                className={cx("flex items-center gap-3 rounded-control border-2 bg-raised px-3 py-2 text-left", d === target ? "border-tone" : "border-transparent hover:bg-line")}
              >
                <DeviceDot device={d} />
                <span className="min-w-0">
                  <span className="block truncate leading-tight font-medium">{d.name}</span>
                  <DeviceState device={d} />
                </span>
              </button>
            ))}
          </div>
          <Button disabled={!ready || !target} className="mt-4 w-full" onClick={() => target && void attempt(() => engine.send(target.id))}>
            <Send />{t("transfer.send")}
          </Button>
          <p className="mt-2 text-[13px] text-dim">
            {outbox.length === 0 ? t("transfer.nothing") : target && !target.online ? t("transfer.offlineHint") : null}
          </p>
        </>
      )}
    </aside>
  );
}

function Row({ entry }: { entry: OutboxEntry }) {
  const { t, n, bytes } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const Icon = entry.isFolder ? Folder : File;
  const bad = entry.state === "unreadable";
  return (
    <li className="flex min-h-14 items-center gap-3.5 border-b border-line py-2 pr-2.5 pl-4 last:border-0">
      <Icon className={cx("size-5 shrink-0", bad ? "text-danger" : "text-tone-ink")} aria-hidden />
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium" title={entry.name}>{entry.name}</p>
        <p className={cx("text-[13px]", bad ? "text-danger" : "text-dim")}>
          {bad ? t("transfer.unreadable") : (
            <>
              {entry.isFolder && `${n("common.files", entry.files)}, `}{bytes(entry.bytes)}
              {entry.state === "measuring" && ` (${t("transfer.measuring")})`}
              {entry.skipped > 0 && <span className="text-faint">. {n("transfer.skipped", entry.skipped)}</span>}
            </>
          )}
        </p>
      </div>
      <IconButton label={t("common.remove")} onClick={() => void attempt(() => engine.removeOutbox(entry.id))}><X /></IconButton>
    </li>
  );
}
