import { Send } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";
import { useApp } from "@/stores/app";
import { IconButton, Menu } from "./ui";

/** "Send to..." with the paired devices. Hidden while there are none. */
export function SendMenu({ onSend, onlineOnly }: { onSend: (devices: string[]) => void; onlineOnly?: boolean }) {
  const { t } = useI18n();
  const devices = useApp((s) => s.devices).filter((d) => !d.paused && !d.forgotUs && (!onlineOnly || d.online));
  if (devices.length === 0) return null;
  return (
    <Menu
      trigger={<IconButton label={t("share.sendTo")}><Send /></IconButton>}
      items={[
        ...devices.map((d) => ({ label: d.name, onSelect: () => onSend([d.id]) })),
        ...(devices.length > 1 ? [{ label: t("share.all"), onSelect: () => onSend(devices.map((d) => d.id)) }] : []),
      ]}
    />
  );
}
