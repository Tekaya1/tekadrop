import { FolderOpen } from "lucide-react";
import { useState } from "react";
import { Empty, LoadError, Loading, PageHeader } from "@/components/common";
import { TransferRow } from "@/components/TransferRow";
import { cx, IconButton, SearchField, Select } from "@/components/ui";
import { useDebounced } from "@/hooks/useDebounced";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine, knownError } from "@/services/engine";
import { useApp } from "@/stores/app";
import type { Direction, TransferFilter, TransferStatus } from "@/types";

const STATUSES: TransferStatus[] = ["running", "paused", "completed", "failed", "cancelled"];

export function History() {
  const { t, bytes, when } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const [query, setQuery] = useState("");
  const [direction, setDirection] = useState<Direction | "any">("any");
  const [status, setStatus] = useState<TransferStatus | "any">("any");
  const filter: TransferFilter = {
    query: useDebounced(query.trim()),
    direction: direction === "any" ? null : direction,
    status: status === "any" ? null : status,
  };
  const { data, error, reload } = useEngine("transfers", () => engine.transfers(filter), JSON.stringify(filter));
  const filtered = Boolean(filter.query || filter.direction || filter.status);

  return (
    <>
      <PageHeader title={t("nav.history")} />
      <div className="mb-5 flex flex-wrap gap-2">
        <SearchField value={query} onChange={setQuery} label={t("history.search")} />
        <Select
          label={t("history.direction")}
          value={direction}
          onChange={setDirection}
          options={[
            { value: "any", label: t("history.anyDirection") },
            { value: "sent", label: t("history.sent") },
            { value: "received", label: t("history.received") },
          ]}
        />
        <Select
          label={t("history.status")}
          value={status}
          onChange={setStatus}
          options={[{ value: "any", label: t("history.anyStatus") }, ...STATUSES.map((s) => ({ value: s, label: t(`history.${s}`) }))]}
        />
      </div>
      {error ? <LoadError code={error} onRetry={reload} />
        : !data ? <Loading />
        : data.length === 0 ? (
          <Empty title={t(filtered ? "history.noMatch" : "history.empty")} body={t(filtered ? "history.noMatchBody" : "history.emptyBody")} />
        ) : (
          <>
          <ul className="hidden divide-y divide-line rounded-list bg-surface px-4 phone:block">
            {data.map((x) => (
              <li key={x.id} className="py-2">
                <TransferRow transfer={x} />
                <p className="flex items-center justify-between text-[13px] text-dim">
                  <span>{x.sourceName} → {x.destinationName}</span>
                  <span>{when(x.startedAt)}</span>
                </p>
              </li>
            ))}
          </ul>
          <div className="overflow-x-auto rounded-list bg-surface phone:hidden">
            <table className="w-full min-w-[720px] text-left">
              <thead className="text-dim">
                <tr className="border-b border-line [&>th]:px-4 [&>th]:py-3 [&>th]:font-medium">
                  <th>{t("history.name")}</th><th>{t("history.route")}</th><th className="text-right">{t("history.size")}</th>
                  <th>{t("history.date")}</th><th>{t("history.status")}</th><th>{t("history.check")}</th><th className="w-12"><span className="sr-only">{t("transfer.show")}</span></th>
                </tr>
              </thead>
              <tbody>
                {data.map((x) => (
                  <tr key={x.id} className="border-b border-line last:border-0 [&>td]:px-4 [&>td]:py-3">
                    <td className="max-w-60 truncate font-medium" title={x.itemName}>{x.itemName}{x.rootCount > 1 && <span className="font-normal text-dim"> +{x.rootCount - 1}</span>}</td>
                    <td className="text-dim">{x.sourceName} → {x.destinationName}</td>
                    <td className="text-right">{bytes(x.totalBytes)}</td>
                    <td className="whitespace-nowrap text-dim">{when(x.startedAt)}</td>
                    <td title={x.error ? t(`error.${knownError(x.error)}`) : undefined} className={cx(x.status === "failed" && "text-danger")}>{t(`history.${x.status}`)}</td>
                    <td className={cx(x.verification === "mismatch" && "text-danger", x.verification === "pending" && "text-faint")}>{t(`history.${x.verification}`)}</td>
                    <td className="py-1!">
                      {x.direction === "received" && x.status === "completed" && (
                        <IconButton label={t("transfer.show")} onClick={() => void attempt(() => engine.showTransfer(x.id))}><FolderOpen /></IconButton>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          </>
        )}
    </>
  );
}
