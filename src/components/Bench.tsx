import { FolderPlus, Plus } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";
import type { Device } from "@/types";
import { DeviceDot, DeviceState } from "./DeviceState";
import { Button, cx } from "./ui";

/**
 * This computer, its cable, and whatever is at the other end. With no paired
 * device the cable really ends in a loose plug: the picture never claims a
 * connection that does not exist.
 */
export function Bench({ devices }: { devices: Device[] }) {
  const { t, n, bytes } = useI18n();
  const name = useApp((s) => s.info?.settings.deviceName);
  const os = useApp((s) => s.info?.system.os);
  const outbox = useApp((s) => s.outbox);
  const dragging = useApp((s) => s.dragging);
  const go = useApp((s) => s.go);
  const attempt = useApp((s) => s.attempt);
  const setPairingOpen = useApp((s) => s.setPairingOpen);
  const moving = useApp((s) => s.live.some((x) => x.state === "running"));

  const files = outbox.reduce((sum, e) => sum + e.files, 0);
  const size = outbox.reduce((sum, e) => sum + e.bytes, 0);
  const pick = (choose: () => Promise<boolean>) =>
    void attempt(async () => {
      if (await choose()) go("transfer");
    });

  return (
    <section
      className={cx(
        "overflow-hidden rounded-panel border-2 bg-surface transition-colors duration-150",
        dragging ? "border-tone" : "border-transparent",
      )}
    >
      <div className="relative grid h-64 grid-cols-[minmax(190px,230px)_1fr_minmax(170px,230px)] items-center px-8 max-[820px]:h-56 max-[820px]:px-5 phone:h-44 phone:grid-cols-[84px_1fr_minmax(0,152px)] phone:px-4">
        <div className="z-10 flex flex-col items-center text-center">
          {isPhone ? <Phone /> : <Laptop />}
          <p className="mt-3 max-w-full truncate text-base font-semibold">{name}</p>
          <p className="max-w-full truncate text-dim phone:hidden">{os}</p>
        </div>

        <Cable live={dragging || moving} plugged={devices.some((d) => d.online)} />

        <div className={cx("z-10", !devices.some((d) => d.online) && "pl-14 phone:pl-11")}>
          {devices.length === 0 ? (
            <div>
              <p className="text-base font-semibold">{t("overview.noDevice")}</p>
              <p className="mt-0.5 mb-3 text-dim">{t("overview.noDeviceBody")}</p>
              <Button variant="secondary" onClick={() => setPairingOpen(true)}>{t("overview.pair")}</Button>
            </div>
          ) : (
            <ul className="flex flex-col gap-2">
              {devices.slice(0, 4).map((d) => (
                <li key={d.id} data-tone={d.color}>
                  <button type="button" onClick={() => go("devices")} className="flex w-full items-center gap-3 rounded-control bg-raised px-3 py-1.5 text-left hover:bg-line">
                    <DeviceDot device={d} />
                    <span className="min-w-0">
                      <span className="block truncate leading-tight font-medium">{d.name}</span>
                      <DeviceState device={d} />
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>

      <div className="flex min-h-16 flex-wrap items-center gap-2 border-t border-line px-6 py-3 phone:px-4 phone:pb-4">
        <p className="mr-auto min-w-0 font-medium max-[820px]:basis-full" aria-live="polite">
          {dragging ? t("overview.drop") : files > 0 ? (
            <>{n("overview.ready", files)} <span className="text-dim">({bytes(size)})</span></>
          ) : t(isPhone ? "phone.lead" : "overview.lead")}
        </p>
        {outbox.length > 0 && <Button variant="secondary" onClick={() => go("transfer")}>{t("overview.review")}</Button>}
        {!isPhone && <Button variant="quiet" onClick={() => pick(engine.pickFolders)}><FolderPlus />{t("transfer.folder")}</Button>}
        <Button className="phone:flex-1" onClick={() => pick(engine.pickFiles)}><Plus />{t(isPhone ? "phone.choose" : "overview.chooseFiles")}</Button>
      </div>
    </section>
  );
}

function Phone() {
  return (
    <svg width="58" height="98" viewBox="0 0 58 98" fill="none" aria-hidden>
      <rect x="2" y="2" width="54" height="94" rx="12" fill="var(--tone)" />
      <rect x="8" y="9" width="42" height="80" rx="6" fill="var(--bg)" />
      <path d="M18.0 37.0H40.0" stroke="var(--dim)" strokeWidth="6.0" strokeLinecap="round" />
      <path d="M29.0 42.6C31.6 47.4 36.4 51.1 36.4 56.6A7.4 7.4 0 1 1 21.6 56.6C21.6 51.1 26.4 47.4 29.0 42.6Z" fill="var(--tone)" />
    </svg>
  );
}

function Laptop() {
  return (
    <svg width="148" height="98" viewBox="0 0 148 98" fill="none" aria-hidden>
      <rect x="21" y="3" width="106" height="74" rx="10" fill="var(--tone)" />
      <rect x="28" y="10" width="92" height="60" rx="5" fill="var(--bg)" />
      <path d="M4 82h140v3a10 10 0 0 1-10 10H14A10 10 0 0 1 4 85z" fill="var(--tone)" />
      <path d="M60 82h28v1.5a3 3 0 0 1-3 3H63a3 3 0 0 1-3-3z" fill="var(--bg)" opacity=".45" />
      <path d="M59.0 23.7H89.0" stroke="var(--dim)" strokeWidth="8.2" strokeLinecap="round" />
      <path d="M74.0 31.3C77.5 37.8 84.1 42.9 84.1 50.3A10.1 10.1 0 1 1 63.9 50.3C63.9 42.9 70.5 37.8 74.0 31.3Z" fill="var(--tone)" />
    </svg>
  );
}

/** Stretches with the window; the plug keeps its shape because it is separate. */
function Cable({ live, plugged }: { live: boolean; plugged: boolean }) {
  const path = "M0 54C22 54 20 86 46 86C70 86 66 50 100 50";
  return (
    <div className="relative -ml-11 h-full max-[820px]:-ml-7 phone:-ml-3 phone:h-32 phone:self-start" aria-hidden>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" fill="none" className="absolute inset-0 size-full">
        <path d={path} stroke="var(--tone)" strokeWidth="7" strokeLinecap="round" vectorEffect="non-scaling-stroke" />
        {live && <path className="cable-live" d={path} stroke="#1a2134" strokeWidth="3" strokeLinecap="round" vectorEffect="non-scaling-stroke" />}
      </svg>
      {!plugged && (
        <svg width="46" height="30" viewBox="0 0 46 30" fill="none" className="absolute top-1/2 left-full -translate-y-1/2">
          <rect x="-2" y="3" width="28" height="24" rx="6" fill="var(--tone)" />
          <path d="M28 10h10M28 20h10" stroke="var(--dim)" strokeWidth="4" strokeLinecap="round" />
        </svg>
      )}
    </div>
  );
}
