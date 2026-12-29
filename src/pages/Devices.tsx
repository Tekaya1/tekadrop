import { EllipsisVertical, Link2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import { ColorPicker, Empty, LoadError, PageHeader } from "@/components/common";
import { DeviceDot, DeviceState } from "@/components/DeviceState";
import { Button, Confirm, cx, inputClass, Menu, Modal, Switch } from "@/components/ui";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { useApp } from "@/stores/app";
import type { Device, DevicePatch } from "@/types";

export function Devices() {
  const { t } = useI18n();
  const devices = useApp((s) => s.devices);
  const setPairingOpen = useApp((s) => s.setPairingOpen);
  const network = useEngine("nearby", engine.network);
  return (
    <>
      <PageHeader title={t("nav.devices")}>
        <Button onClick={() => setPairingOpen(true)}><Link2 />{t("devices.pair")}</Button>
      </PageHeader>
      <ThisDevice />
      <h2 className="mt-10 mb-3">{t("devices.trusted")}</h2>
      {network.data?.running === false ? <LoadError code="network" onRetry={network.reload} />
        : devices.length === 0 ? <Empty title={t("devices.none")} body={t("devices.noneBody")} />
        : <ul className="flex flex-col gap-3">{devices.map((d) => <Trusted key={d.id} device={d} />)}</ul>}
    </>
  );
}

function Trusted({ device: d }: { device: Device }) {
  const { t, when } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const setPairingOpen = useApp((s) => s.setPairingOpen);
  const clipboardSync = useApp((s) => s.info?.settings.clipboardSync ?? false);
  const patchSettings = useApp((s) => s.patchSettings);
  const [name, setName] = useState<string | null>(null);
  const [removing, setRemoving] = useState(false);
  const update = (patch: DevicePatch) => attempt(() => engine.updateDevice(d.id, patch));

  return (
    <li data-tone={d.color} className="rounded-panel bg-surface">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-6 py-4 phone:px-5">
        <DeviceDot device={d} />
        <div className="min-w-0 flex-1 basis-40">
          <p className="truncate text-base font-semibold">{d.name}</p>
          <p className="truncate text-dim">{d.os}</p>
        </div>
        <div className="text-right">
          <DeviceState device={d} />
          <p className="text-[13px] text-faint">
            {d.online ? [d.address, d.latency !== null && t("devices.latency", { ms: Math.max(1, d.latency) })].filter(Boolean).join(", ")
              : d.lastSeenAt ? t("devices.lastSeen", { when: when(d.lastSeenAt) }) : t("devices.never")}
          </p>
        </div>
        {d.forgotUs ? <Button variant="secondary" onClick={() => setPairingOpen(true)}>{t("devices.pair")}</Button>
          : d.paused ? <Button variant="secondary" onClick={() => void update({ paused: false })}>{t("devices.reconnect")}</Button>
          : !d.online && <Button variant="secondary" onClick={() => void attempt(() => engine.retryDevice(d.id))}>{t("devices.retry")}</Button>}
        <Menu
          trigger={<Button variant="quiet" className="w-9 px-0" aria-label={t("devices.more", { name: d.name })}><EllipsisVertical /></Button>}
          items={[
            { label: t("devices.rename"), onSelect: () => setName(d.name) },
            ...(d.paused ? [] : [{ label: t("devices.disconnect"), onSelect: () => void update({ paused: true }) }]),
            { label: t("devices.remove"), onSelect: () => setRemoving(true) },
          ]}
        />
      </div>
      <div className="grid grid-cols-2 gap-x-8 border-t border-line px-6 py-2 phone:px-5 max-[820px]:grid-cols-1">
        <Permission label={t("devices.allowFiles")} name={d.name} checked={d.allowFiles} onChange={(allowFiles) => void update({ allowFiles })} />
        <Permission label={t("devices.autoAccept")} name={d.name} checked={d.allowFiles && d.autoAccept} disabled={!d.allowFiles} onChange={(autoAccept) => void update({ autoAccept })} />
        <Permission
          label={t("devices.allowClipboard")}
          name={d.name}
          checked={d.allowClipboard && clipboardSync}
          onChange={(allowClipboard) => void update({ allowClipboard }).then((ok) => {
            // The person means "share with this one", so the main switch follows.
            if (ok && allowClipboard && !clipboardSync) void patchSettings({ clipboardSync: true });
          })}
        />
        <Permission label={t("devices.allowInbox")} name={d.name} checked={d.allowInbox} onChange={(allowInbox) => void update({ allowInbox })} />
      </div>
      <Modal open={name !== null} onClose={() => setName(null)} title={t("devices.rename")}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name !== null) void update({ name }).then((ok) => ok && setName(null));
          }}
        >
          <input autoFocus maxLength={40} aria-label={t("welcome.name")} value={name ?? ""} onChange={(e) => setName(e.target.value)} className={cx(inputClass, "h-10 bg-bg")} />
          <div className="mt-6 flex justify-end gap-2">
            <Button variant="secondary" onClick={() => setName(null)}>{t("common.cancel")}</Button>
            <Button type="submit" disabled={!name?.trim()}>{t("common.save")}</Button>
          </div>
        </form>
      </Modal>
      <Confirm
        open={removing}
        onClose={() => setRemoving(false)}
        onConfirm={() => void attempt(() => engine.forgetDevice(d.id))}
        title={t("devices.removeTitle", { name: d.name })}
        body={t("devices.removeBody")}
        action={t("devices.remove")}
      />
    </li>
  );
}

function Permission(p: { label: string; name: string; checked: boolean; disabled?: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="flex min-h-11 items-center justify-between gap-4">
      <span className={cx(p.disabled && "text-faint")}>{p.label}</span>
      <Switch label={`${p.label}: ${p.name}`} checked={p.checked} disabled={p.disabled ?? false} onChange={p.onChange} />
    </div>
  );
}

function ThisDevice() {
  const { t } = useI18n();
  const info = useApp((s) => s.info);
  const patchSettings = useApp((s) => s.patchSettings);
  const refresh = useApp((s) => s.load);
  const [name, setName] = useState<string | null>(null);
  if (!info) return null;
  const { settings, system } = info;

  async function save() {
    if (name !== null && (name.trim() === settings.deviceName || (await patchSettings({ deviceName: name })))) setName(null);
  }

  return (
    <section className="overflow-hidden rounded-panel bg-surface">
      <div className="flex min-h-28 flex-wrap items-end justify-between gap-4 bg-tone px-7 py-5 text-ink phone:px-5">
        <div className="min-w-0">
          <p className="font-medium opacity-80">{t("devices.this")}</p>
          <p className="truncate text-3xl font-bold tracking-tight">{settings.deviceName}</p>
        </div>
        {name === null && (
          <button type="button" onClick={() => setName(settings.deviceName)} className="h-9 rounded-control bg-ink px-3.5 font-semibold text-white focus-visible:outline-ink">
            {t("devices.rename")}
          </button>
        )}
      </div>
      {name !== null && (
        <form onSubmit={(e) => { e.preventDefault(); void save(); }} className="flex flex-wrap items-end gap-2 border-b border-line px-7 py-5">
          <label className="min-w-52 flex-1">
            <span className="mb-1.5 block text-dim">{t("devices.renameHint")}</span>
            <input
              autoFocus
              maxLength={40}
              value={name}
              aria-label={t("welcome.name")}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Escape") setName(null); }}
              className={cx(inputClass, "h-9 bg-bg")}
            />
          </label>
          <Button variant="secondary" onClick={() => setName(null)}>{t("common.cancel")}</Button>
          <Button type="submit" disabled={!name.trim()}>{t("common.save")}</Button>
        </form>
      )}
      <dl className="grid grid-cols-2 gap-x-8 gap-y-6 px-7 py-6 max-[820px]:grid-cols-1 phone:px-5">
        <Fact label={t("devices.color")}><ColorPicker value={settings.deviceColor} onChange={(deviceColor) => void patchSettings({ deviceColor })} /></Fact>
        <Fact label={t("devices.system")}>{system.os}</Fact>
        <Fact label={t("devices.address")}>
          {system.addresses.length ? system.addresses.join(", ") : (
            <span className="flex items-center gap-3">{t("devices.offline")}
              <button type="button" onClick={() => void refresh()} className="rounded font-medium text-tone-ink hover:underline">{t("common.retry")}</button>
            </span>
          )}
        </Fact>
        <Fact label={t("devices.id")}>{settings.deviceId.slice(0, 32).replace(/(.{4})(?=.)/g, "$1 ")}</Fact>
      </dl>
    </section>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="mb-1 text-dim">{label}</dt>
      <dd data-selectable className="break-words">{children}</dd>
    </div>
  );
}
