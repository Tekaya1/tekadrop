import { useI18n } from "@/hooks/useI18n";
import type { Device } from "@/types";
import { cx } from "./ui";

/** "Connected", or why not. */
export function DeviceState({ device }: { device: Device }) {
  const { t } = useI18n();
  const key = device.forgotUs ? "device.forgotUs" : device.paused ? "device.paused" : device.online ? "device.online" : "device.offline";
  return <span className={cx("text-[13px]", device.online ? "text-tone-ink" : "text-dim")}>{t(key)}</span>;
}

/** The colour of a device: full when connected, a ring when not. */
export function DeviceDot({ device }: { device: Device }) {
  return <span className={cx("size-3 shrink-0 rounded-full", device.online ? "bg-tone" : "border-2 border-tone opacity-70")} />;
}
