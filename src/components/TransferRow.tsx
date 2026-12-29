import { ArrowDownLeft, ArrowUpRight } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";
import type { Transfer } from "@/types";

/** One transfer on one line, for short lists. */
export function TransferRow({ transfer }: { transfer: Transfer }) {
  const { t, bytes } = useI18n();
  const Icon = transfer.direction === "sent" ? ArrowUpRight : ArrowDownLeft;
  return (
    <div className="flex h-10 items-center gap-3">
      <Icon className="size-4 shrink-0 text-tone-ink" aria-label={t(`history.${transfer.direction}`)} />
      <span className="min-w-0 flex-1 truncate">{transfer.itemName}</span>
      <span className="text-dim">{bytes(transfer.totalBytes)}</span>
      <span className="w-20 text-right text-faint">{t(`history.${transfer.status}`)}</span>
    </div>
  );
}
