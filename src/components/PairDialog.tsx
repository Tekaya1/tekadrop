import { Check, ChevronRight, Copy, LoaderCircle, RefreshCw, ScanLine } from "lucide-react";
import { useEffect, useState } from "react";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine, knownError } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";
import type { Pairing, PairingStep } from "@/types";
import { LoadError } from "./common";
import { Scanner } from "./Scanner";
import { QrCode } from "./QrCode";
import { Button, cx, inputClass, Modal } from "./ui";

/** Others can ask to pair only while this window is open. */
export function PairDialog() {
  const open = useApp((s) => s.pairingOpen);
  const setOpen = useApp((s) => s.setPairingOpen);
  const { t } = useI18n();
  return (
    <Modal open={open} wide onClose={() => setOpen(false)} title={t("pair.title")}>
      <Content onClose={() => setOpen(false)} />
    </Modal>
  );
}

function Content({ onClose }: { onClose: () => void }) {
  const attempt = useApp((s) => s.attempt);
  const { data, error, reload } = useEngine("pairing", engine.pairing);

  useEffect(() => {
    void attempt(engine.openPairing).then((ok) => {
      const { pairLink } = useApp.getState();
      if (!ok || !pairLink) return;
      useApp.setState({ pairLink: null });
      void attempt(() => engine.pairManually(pairLink));
    });
    return () => {
      void attempt(engine.closePairing);
    };
  }, [attempt]);

  if (error) return <LoadError code={error} onRetry={reload} />;
  if (!data) return <div className="h-72" />;
  return data.step ? <Step pairing={data} step={data.step} onClose={onClose} /> : <Choose pairing={data} />;
}

function Choose({ pairing }: { pairing: Pairing }) {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const nearby = useEngine("nearby", engine.nearby);
  const network = useEngine("nearby", engine.network);
  const [text, setText] = useState("");
  const [scanning, setScanning] = useState(false);

  if (scanning)
    return (
      <Scanner
        onClose={() => setScanning(false)}
        onFound={(link) => {
          setScanning(false);
          void attempt(() => engine.pairManually(link));
        }}
      />
    );
  return (
    <div>
      <p className="-mt-2 mb-5 text-dim">{t(isPhone ? "phone.pairBody" : "pair.body")}</p>
      {isPhone && <Button className="mb-7 w-full" onClick={() => setScanning(true)}><ScanLine />{t("phone.scan")}</Button>}
      <div className="grid grid-cols-[1fr_220px] gap-8 max-[700px]:grid-cols-1">
        <div className="flex min-w-0 flex-col">
          <h2 className="mb-2">{t("pair.nearby")}</h2>
          {nearby.data && nearby.data.length > 0 ? (
            <ul className="flex max-h-56 flex-col gap-1.5 overflow-y-auto">
              {nearby.data.map((d) => (
                <li key={d.id}>
                  <button
                    type="button"
                    data-tone={d.color}
                    onClick={() => void attempt(() => engine.pairNearby(d.id))}
                    className="flex h-14 w-full items-center gap-3 rounded-control bg-raised px-4 text-left hover:bg-line"
                  >
                    <span className="size-3 shrink-0 rounded-full bg-tone" />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate leading-tight font-semibold">{d.name}</span>
                      <span className="block truncate text-[13px] text-dim">{d.os}</span>
                    </span>
                    <ChevronRight className="size-4 shrink-0 text-faint" aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="flex items-start gap-2.5 py-3 text-dim">
              {network.data?.discovery === false ? t("pair.noDiscovery") : (
                <><LoaderCircle className="mt-0.5 size-4 shrink-0 animate-spin text-tone-ink" aria-hidden />{t("pair.searching")}</>
              )}
            </p>
          )}
          <form
            className="mt-auto pt-6"
            onSubmit={(e) => {
              e.preventDefault();
              void attempt(() => engine.pairManually(text)).then((ok) => ok && setText(""));
            }}
          >
            <label>
              <span className="mb-1.5 block font-medium">{t("pair.manual")}</span>
              <span className="flex gap-2">
                <input value={text} onChange={(e) => setText(e.target.value)} placeholder={t("pair.manualHint")} className={cx(inputClass, "h-9 bg-bg")} />
                <Button type="submit" variant="secondary" disabled={!text.trim()}>{t("pair.connect")}</Button>
              </span>
            </label>
          </form>
        </div>
        {/* A PC has no camera to read a code from the phone. */}
        {!isPhone && <LinkPanel pairing={pairing} />}
      </div>
    </div>
  );
}

function LinkPanel({ pairing: { link } }: { pairing: Pairing }) {
  const { t, duration } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const [left, setLeft] = useState(link?.secondsLeft ?? 0);
  const [had, setHad] = useState(link !== null);

  useEffect(() => {
    if (!link) return;
    setHad(true);
    const end = Date.now() + link.secondsLeft * 1000;
    const tick = () => setLeft(Math.max(0, Math.ceil((end - Date.now()) / 1000)));
    tick();
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  }, [link]);

  const valid = link !== null && left > 0;
  return (
    <div className="max-[700px]:max-w-56">
      <h2 className="mb-2">{t("pair.code")}</h2>
      {valid ? (
        <>
          <QrCode cells={link.qr} label={t("pair.code")} />
          <p className="mt-2 text-[13px] text-dim">{t("pair.left", { time: duration(left) })}</p>
          <Button variant="secondary" className="mt-2 w-full" onClick={() => void attempt(engine.copyPairingLink, t("pair.copied"))}>
            <Copy />{t("pair.copy")}
          </Button>
          <p className="mt-2 text-[13px] text-dim">{t("pair.codeHint")}</p>
        </>
      ) : (
        <>
          <p className="text-dim">{t(had ? "pair.expired" : "pair.noNetwork")}</p>
          <Button variant="secondary" className="mt-3 w-full" onClick={() => void attempt(engine.openPairing)}>
            <RefreshCw />{t("pair.renew")}
          </Button>
        </>
      )}
    </div>
  );
}

function Step({ pairing, step, onClose }: { pairing: Pairing; step: PairingStep; onClose: () => void }) {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const name = pairing.peer?.name ?? "";
  const decide = (accept: boolean) => void attempt(() => engine.decidePairing(accept));

  return (
    <div data-tone={pairing.peer?.color} aria-live="polite" className="flex min-h-72 flex-col items-center justify-center py-4 text-center">
      {step.step === "connecting" && (
        <>
          <LoaderCircle className="size-9 animate-spin text-tone-ink" aria-hidden />
          <p className="mt-5 text-lg font-semibold">{name ? t("pair.connectingTo", { name }) : t("pair.connecting")}</p>
        </>
      )}
      {(step.step === "confirm" || step.step === "waiting") && step.digits && <Digits value={step.digits} />}
      {step.step === "confirm" && (
        <>
          <p className="mt-7 text-lg font-semibold">{t(step.digits ? "pair.same" : "pair.linkAsk", { name })}</p>
          <p className="mt-1 max-w-[46ch] text-dim">{step.digits ? t("pair.sameBody") : t("pair.linkBody", { os: pairing.peer?.os ?? "" })}</p>
          <div className="mt-6 flex gap-2">
            <Button variant="secondary" onClick={() => decide(false)}>{t("pair.no")}</Button>
            <Button onClick={() => decide(true)}>{t(step.digits ? "pair.yes" : "pair.accept")}</Button>
          </div>
        </>
      )}
      {step.step === "waiting" && (
        <p className="mt-7 flex items-center gap-2.5 text-lg font-semibold">
          <LoaderCircle className="size-5 animate-spin text-tone-ink" aria-hidden />{t("pair.waiting", { name })}
        </p>
      )}
      {step.step === "done" && (
        <>
          <span className="grid size-14 place-items-center rounded-full bg-tone text-ink"><Check className="size-7" aria-hidden /></span>
          <p className="mt-5 text-lg font-semibold">{t("pair.done", { name })}</p>
          <p className="mt-1 max-w-[46ch] text-dim">{t("pair.doneBody")}</p>
          <Button autoFocus className="mt-6" onClick={onClose}>{t("pair.finish")}</Button>
        </>
      )}
      {step.step === "failed" && (
        <>
          <p className="text-lg font-semibold">{t("pair.failed")}</p>
          <p className="mt-1 max-w-[52ch] text-dim">{t(`error.${knownError(step.error)}`)}</p>
          <Button autoFocus className="mt-6" onClick={() => void attempt(engine.openPairing)}>{t("common.retry")}</Button>
        </>
      )}
    </div>
  );
}

function Digits({ value }: { value: string }) {
  return (
    <p data-digits={value} aria-label={value.split("").join(" ")} className="flex gap-5 text-[56px] phone:text-[44px] leading-none font-bold tracking-[0.04em] text-tone-ink tabular-nums">
      <span>{value.slice(0, 3)}</span><span>{value.slice(3)}</span>
    </p>
  );
}
