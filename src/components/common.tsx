import type { ReactNode } from "react";
import { useI18n } from "@/hooks/useI18n";
import { useApp } from "@/stores/app";
import { DEVICE_COLORS, type DeviceColor, type ErrorCode } from "@/types";
import { Button, cx } from "./ui";

/** Title line of a page, with its actions on the right. */
export function PageHeader({ title, body, children }: { title: string; body?: string; children?: ReactNode }) {
  return (
    <header className="mb-6 flex flex-wrap items-end justify-between gap-x-6 gap-y-3">
      <div className="min-w-0">
        <h1>{title}</h1>
        {body && <p className="mt-1.5 max-w-[76ch] text-dim">{body}</p>}
      </div>
      {children && <div className="flex shrink-0 gap-2">{children}</div>}
    </header>
  );
}

/** What a view says when it has nothing to show. */
export function Empty({ title, body, children }: { title: string; body: string; children?: ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-1 rounded-panel border border-dashed border-line px-7 py-9">
      <LoosePlug />
      <p className="mt-4 text-base font-semibold">{title}</p>
      <p className="max-w-[58ch] text-dim">{body}</p>
      {children && <div className="mt-4 flex gap-2">{children}</div>}
    </div>
  );
}

/** The TekaDrop way to draw "nothing here": a cable that leads nowhere yet. */
function LoosePlug() {
  return (
    <svg width="92" height="30" viewBox="0 0 92 30" fill="none" aria-hidden>
      <path d="M2 8C22 8 22 24 42 24C54 24 54 15 64 15" stroke="var(--line)" strokeWidth="4" strokeLinecap="round" />
      <rect x="64" y="8" width="16" height="14" rx="4" fill="var(--tone)" />
      <path d="M80 12h7M80 18h7" stroke="var(--faint)" strokeWidth="2.5" strokeLinecap="round" />
    </svg>
  );
}

export function LoadError({ code, onRetry }: { code: ErrorCode; onRetry: () => void }) {
  const { t } = useI18n();
  return (
    <div role="alert" className="flex flex-col items-start gap-3 rounded-list border border-danger/50 p-5">
      <p className="max-w-[62ch]">{t(`error.${code}`)}</p>
      <Button variant="secondary" onClick={onRetry}>{t("common.retry")}</Button>
    </div>
  );
}

export function Loading({ rows = 3 }: { rows?: number }) {
  const { t } = useI18n();
  return (
    <div role="status" aria-label={t("common.loading")} className="flex flex-col gap-2">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="h-16 rounded-list bg-surface" />
      ))}
    </div>
  );
}

/** A dot in the colour of the device something came from, and its name. */
export function Origin({ device }: { device: string | null }) {
  const { t } = useI18n();
  const own = useApp((s) => s.info?.settings.deviceName);
  const source = useApp((s) => s.devices.find((d) => d.id === device));
  if (device === null) return <span title={own} className="size-2 shrink-0 rounded-full bg-tone" />;
  return (
    <span data-tone={source?.color} className="flex shrink-0 items-center gap-1.5">
      <span className="size-2 rounded-full bg-tone" />{source?.name ?? t("share.removedDevice")}
    </span>
  );
}

export function ColorPicker({ value, onChange }: { value: DeviceColor; onChange: (c: DeviceColor) => void }) {
  const { t } = useI18n();
  return (
    <div role="radiogroup" aria-label={t("devices.color")} className="flex gap-2">
      {DEVICE_COLORS.map((color) => (
        <button
          key={color}
          type="button"
          role="radio"
          aria-checked={color === value}
          aria-label={t(`color.${color}`)}
          title={t(`color.${color}`)}
          data-tone={color}
          onClick={() => onChange(color)}
          className={cx(
            "size-8 rounded-full border-4 border-surface bg-tone",
            color === value ? "outline-2 outline-text" : "hover:border-raised",
          )}
        />
      ))}
    </div>
  );
}
