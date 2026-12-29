import { ArrowDownLeft, ArrowUpRight, FolderOpen, Pause, Play, X } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";
import { engine, knownError } from "@/services/engine";
import { useApp } from "@/stores/app";
import type { LiveTransfer } from "@/types";
import { cx, IconButton } from "./ui";

export const isEnded = (x: LiveTransfer) => x.state === "completed" || x.state === "failed" || x.state === "cancelled";

export function LiveTransfers() {
  const { t } = useI18n();
  const live = useApp((s) => s.live);
  if (live.length === 0) return null;
  return (
    <section className="mb-8">
      <h2 className="mb-2">{t("transfer.live")}</h2>
      <ul className="flex flex-col gap-2">
        {[...live].reverse().map((x) => <Row key={x.id} x={x} />)}
      </ul>
    </section>
  );
}

function Row({ x }: { x: LiveTransfer }) {
  const { t, bytes, duration } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const color = useApp((s) => s.devices.find((d) => d.id === x.peerId)?.color);
  const sent = x.direction === "sent";
  const Icon = sent ? ArrowUpRight : ArrowDownLeft;
  const name = x.peerName;
  const movable = x.state === "running" || x.state === "paused" || x.state === "waiting";
  // Empty files have nothing to count.
  const part = x.state === "completed" ? 1 : x.bytes > 0 ? x.done / x.bytes : 0;

  const status = {
    preparing: () => t("transfer.preparing"),
    queued: () => t("transfer.queued"),
    asking: () => t(sent ? "transfer.askingThere" : "transfer.askingHere", { name }),
    waiting: () => t("transfer.waiting", { name }),
    running: () => [
      t("transfer.speed", { speed: bytes(x.speed) }),
      ...(x.secondsLeft === null ? [] : [t("transfer.left", { time: duration(x.secondsLeft) })]),
    ].join(", "),
    paused: () => t(x.pausedHere ? "transfer.pausedHere" : "transfer.pausedThere", { name }),
    completed: () => t("transfer.completed"),
    failed: () => t(`error.${knownError(x.error)}`),
    cancelled: () => t("transfer.cancelled"),
  }[x.state]();

  return (
    <li data-tone={color} data-state={x.state} className="rounded-list bg-surface py-3.5 pr-3 pl-4">
      <div className="flex items-start gap-3">
        <Icon className="mt-1 size-5 shrink-0 text-tone-ink" aria-hidden />
        <div className="min-w-0 flex-1">
          <p className="flex gap-2">
            <span className="truncate font-semibold" title={x.name}>{x.name}</span>
            {x.roots > 1 && <span className="shrink-0 text-dim">+{x.roots - 1}</span>}
          </p>
          <p className="text-[13px] text-dim">{t(sent ? "transfer.toPeer" : "transfer.fromPeer", { name })}</p>
        </div>
        <div className="flex">
          {movable && (
            <IconButton label={t(x.pausedHere ? "transfer.resume" : "transfer.pause")} onClick={() => void attempt(() => engine.pauseTransfer(x.id, !x.pausedHere))}>
              {x.pausedHere ? <Play /> : <Pause />}
            </IconButton>
          )}
          {!sent && x.state === "completed" && (
            <IconButton label={t("transfer.show")} onClick={() => void attempt(() => engine.showTransfer(x.id))}><FolderOpen /></IconButton>
          )}
          {isEnded(x)
            ? <IconButton label={t("transfer.dismiss")} onClick={() => void attempt(() => engine.dismissTransfer(x.id))}><X /></IconButton>
            : <IconButton label={t("common.cancel")} onClick={() => void attempt(() => engine.cancelTransfer(x.id))}><X /></IconButton>}
        </div>
      </div>
      <div className="mt-3 pr-2 pl-8">
        <div
          role="progressbar"
          aria-label={x.name}
          aria-valuenow={Math.floor(part * 100)}
          aria-valuemin={0}
          aria-valuemax={100}
          className="h-2 overflow-hidden rounded-full bg-line"
        >
          <div
            className={cx("h-full rounded-full transition-[width] duration-200 ease-linear", x.state === "failed" ? "bg-danger" : "bg-tone", (x.state === "paused" || x.state === "waiting") && "opacity-55")}
            style={{ width: `${part * 100}%` }}
          />
        </div>
        <p className="mt-1.5 flex flex-wrap justify-between gap-x-4 text-[13px]">
          <span className={x.state === "failed" ? "text-danger" : "text-dim"}>{status}</span>
          <span className="text-faint">
            {x.state === "completed" ? bytes(x.bytes) : t("transfer.progress", { done: bytes(x.done), total: bytes(x.bytes) })}
          </span>
        </p>
      </div>
    </li>
  );
}
