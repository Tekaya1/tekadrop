import { Check, ClipboardPlus, Copy, Pin, Plus, ShieldCheck, Trash2 } from "lucide-react";
import { useState } from "react";
import { Empty, LoadError, Loading, Origin, PageHeader } from "@/components/common";
import { Button, cx, IconButton, SearchField, Switch } from "@/components/ui";
import { SendMenu } from "@/components/SendMenu";
import { useDebounced } from "@/hooks/useDebounced";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";
import type { ClipboardEntry } from "@/types";

export function Clipboard() {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const changed = useApp((s) => s.changed);
  const [query, setQuery] = useState("");
  const settled = useDebounced(query.trim());
  const { data, error, reload } = useEngine("clipboard", () => engine.clipboard(settled), settled);
  const save = () => void attempt(async () => { await engine.saveClipboard(); changed("clipboard"); }, t("clipboard.saved"));

  return (
    <>
      <PageHeader title={t("nav.clipboard")} body={t("clipboard.body")}>
        <Button onClick={save}><ClipboardPlus />{t("clipboard.save")}</Button>
      </PageHeader>
      <Sharing />
      {(data?.length || query) ? <div className="mb-4 flex"><SearchField value={query} onChange={setQuery} label={t("clipboard.search")} /></div> : null}
      {error ? <LoadError code={error} onRetry={reload} />
        : !data ? <Loading />
        : data.length > 0 ? <ul className="flex flex-col gap-2">{data.map((entry) => <Row key={entry.id} entry={entry} />)}</ul>
        : settled ? <p className="py-4 text-dim">{t("clipboard.noMatch", { query: settled })}</p>
        : <Empty title={t("clipboard.empty")} body={t("clipboard.emptyBody")} />}
    </>
  );
}

/** Who gets what is copied here. Off until someone turns it on. */
function Sharing() {
  const { t } = useI18n();
  const settings = useApp((s) => s.info?.settings);
  const devices = useApp((s) => s.devices);
  const patchSettings = useApp((s) => s.patchSettings);
  const attempt = useApp((s) => s.attempt);
  const setPairingOpen = useApp((s) => s.setPairingOpen);
  if (!settings) return null;
  const { clipboardSync, clipboardRecord } = settings;
  return (
    <section className="mb-7 rounded-panel bg-surface px-6 py-4 phone:px-4">
      <SwitchRow
        label={t("share.clipboard")}
        hint={t(!clipboardSync ? "share.clipboardOff" : isPhone ? "phone.clipboard" : "share.clipboardOn")}
        checked={clipboardSync}
        onChange={(v) => void patchSettings({ clipboardSync: v })}
      />
      {clipboardSync && (
        <div className="mb-3 flex flex-wrap items-center gap-2">
          {devices.length === 0 ? (
            <Button variant="secondary" onClick={() => setPairingOpen(true)}>{t("devices.pair")}</Button>
          ) : devices.map((d) => (
            <button
              key={d.id}
              type="button"
              role="checkbox"
              aria-checked={d.allowClipboard}
              data-tone={d.color}
              onClick={() => void attempt(() => engine.updateDevice(d.id, { allowClipboard: !d.allowClipboard }))}
              className={cx("flex h-9 items-center gap-2 rounded-control border-2 px-3 font-medium", d.allowClipboard ? "border-tone bg-raised" : "border-line text-dim hover:bg-raised")}
            >
              {d.allowClipboard ? <Check className="size-4 text-tone-ink" aria-hidden /> : <Plus className="size-4" aria-hidden />}{d.name}
            </button>
          ))}
          {devices.filter((d) => d.allowClipboard && (d.clipboardRefused || d.outdated)).map((d) => (
            <p key={d.id} className="basis-full text-[13px] text-dim">
              {t(d.outdated ? "share.outdated" : "share.refusedThere", { name: d.name })}
            </p>
          ))}
        </div>
      )}
      <SwitchRow
        label={t("share.record")}
        hint={t(isPhone ? "phone.recordHint" : "share.recordHint")}
        checked={clipboardRecord}
        onChange={(v) => void patchSettings({ clipboardRecord: v })}
      />
      <p className="mt-2 flex items-start gap-2.5 border-t border-line pt-3.5 text-[13px] text-dim">
        <ShieldCheck className="mt-0.5 size-4 shrink-0 text-tone-ink" aria-hidden />{t("share.secrets")}
      </p>
    </section>
  );
}

function SwitchRow(p: { label: string; hint: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="flex items-center justify-between gap-6 py-2.5">
      <div className="min-w-0">
        <p className="font-semibold">{p.label}</p>
        <p className="text-dim">{p.hint}</p>
      </div>
      <Switch label={p.label} checked={p.checked} onChange={p.onChange} />
    </div>
  );
}

function Row({ entry }: { entry: ClipboardEntry }) {
  const { t, when } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const changed = useApp((s) => s.changed);
  const [open, setOpen] = useState(false);
  const long = !entry.preview && (entry.body.length > 260 || entry.body.split("\n", 5).length > 4);
  const change = (action: () => Promise<void>) => void attempt(async () => { await action(); changed("clipboard"); });

  return (
    <li className="rounded-list bg-surface py-3 pr-3 pl-4">
      <div className="flex items-start gap-3 phone:flex-col phone:gap-1">
        {entry.preview ? (
          <figure className="min-w-0 flex-1 pt-1">
            <img src={entry.preview} alt={t("clipboard.picture", { size: entry.body })} className="max-h-44 max-w-full rounded-control border border-line object-contain" />
          </figure>
        ) : <p data-selectable className={cx("max-w-full min-w-0 flex-1 pt-1 break-words whitespace-pre-wrap", !open && "line-clamp-4")}>{entry.body}</p>}
        <div className="flex">
          <IconButton label={t("common.copy")} onClick={() => void attempt(() => engine.copyClipboard(entry.id), t("clipboard.copied"))}><Copy /></IconButton>
          <IconButton
            label={t(entry.pinned ? "clipboard.unpin" : "clipboard.pin")}
            on={entry.pinned}
            onClick={() => change(() => engine.pinClipboard(entry.id, !entry.pinned))}
          >
            <Pin fill={entry.pinned ? "currentColor" : "none"} />
          </IconButton>
          <SendMenu
            onlineOnly
            onSend={(ids) => void attempt(() => Promise.all(ids.map((id) => engine.sendClipboard(entry.id, id))), t("share.sent"))}
          />
          <IconButton label={t("common.delete")} onClick={() => change(() => engine.deleteClipboard(entry.id))}><Trash2 /></IconButton>
        </div>
      </div>
      <div className="mt-1.5 flex items-center gap-2.5 text-[13px] text-faint">
        <Origin device={entry.sourceDevice} /><span>{when(entry.createdAt)}</span>
        {entry.preview && <span>{t("clipboard.picture", { size: entry.body })}</span>}
        {long && (
          <button type="button" className="rounded font-medium text-dim hover:text-text" onClick={() => setOpen(!open)}>
            {t(open ? "clipboard.less" : "clipboard.more")}
          </button>
        )}
      </div>
    </li>
  );
}
