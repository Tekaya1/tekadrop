import { Copy, Download, ExternalLink, File, FolderOpen, Pencil, Star, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Empty, LoadError, Loading, Origin, PageHeader } from "@/components/common";
import { Button, Confirm, cx, IconButton, inputClass, Menu, Modal, SearchField, Select, Switch } from "@/components/ui";
import { SendMenu } from "@/components/SendMenu";
import { useDebounced } from "@/hooks/useDebounced";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { parseTags, splitLink } from "@/services/text";
import { useApp } from "@/stores/app";
import type { ExportFormat, InboxFilter, InboxItem } from "@/types";

const VIEWS = ["all", "note", "link", "snippet", "file", "favorites"] as const;
type View = (typeof VIEWS)[number];
const VIEW_LABEL = {
  all: "inbox.all", note: "inbox.note", link: "inbox.link", snippet: "inbox.snippets", file: "inbox.files", favorites: "inbox.favorites",
} as const;

export function Inbox() {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const notify = useApp((s) => s.notify);
  const changed = useApp((s) => s.changed);
  const query = useApp((s) => s.inboxQuery);
  const setQuery = useApp((s) => s.setInboxQuery);
  const [view, setView] = useState<View>("all");
  const [tag, setTag] = useState<string | null>(null);
  const [editing, setEditing] = useState<InboxItem | null>(null);
  const [deleting, setDeleting] = useState<InboxItem | null>(null);

  const filter: InboxFilter = {
    query: useDebounced(query.trim()),
    kind: view === "all" || view === "favorites" ? null : view,
    tag,
    favorites: view === "favorites",
  };
  const { data, error, reload } = useEngine("inbox", () => engine.inbox(filter), JSON.stringify(filter));
  const tags = useEngine("inbox", engine.inboxTags);
  const filtered = Boolean(filter.query || filter.tag || view !== "all");
  const reset = () => { setQuery(""); setTag(null); setView("all"); };

  // A tag disappears with its last item; do not stay filtered on it.
  useEffect(() => {
    if (tag && tags.data && !tags.data.some((x) => x.tag === tag)) setTag(null);
  }, [tag, tags.data]);

  const exportAs = (format: ExportFormat) =>
    void attempt(async () => { if (await engine.exportInbox(format)) notify(t("inbox.exported")); });
  const change = (action: () => Promise<void>) => void attempt(async () => { await action(); changed("inbox"); });

  return (
    <>
      <PageHeader title={t("nav.inbox")}>
        <Menu
          trigger={<Button variant="secondary" disabled={!tags.data || (!data?.length && !filtered)}><Download />{t("inbox.export")}</Button>}
          items={[
            { label: t("inbox.exportMarkdown"), onSelect: () => exportAs("markdown") },
            { label: t("inbox.exportJson"), onSelect: () => exportAs("json") },
          ]}
        />
      </PageHeader>
      <Composer onSaved={reset} />

      {(filtered || query || Boolean(data?.length)) && (
        <div className="mt-7 mb-4 flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <div role="group" className="flex flex-wrap gap-0.5">
              {VIEWS.map((v) => (
                <button
                  key={v}
                  type="button"
                  aria-pressed={view === v}
                  onClick={() => setView(v)}
                  className={cx("h-9 rounded-control px-3 font-medium phone:px-2.5", view === v ? "bg-raised text-text" : "text-dim hover:text-text")}
                >
                  {t(VIEW_LABEL[v])}
                </button>
              ))}
            </div>
            <SearchField value={query} onChange={setQuery} label={t("inbox.search")} />
          </div>
          {Boolean(tags.data?.length) && (
            <div role="group" aria-label={t("inbox.tags")} className="flex flex-wrap gap-1.5">
              {tags.data?.slice(0, 16).map((x) => (
                <Tag key={x.tag} name={x.tag} count={x.count} on={x.tag === tag} onClick={() => setTag(x.tag === tag ? null : x.tag)} />
              ))}
            </div>
          )}
        </div>
      )}

      {error ? <LoadError code={error} onRetry={reload} />
        : !data ? <div className="mt-7"><Loading /></div>
        : data.length > 0 ? (
          <ul className="flex flex-col gap-2">
            {data.map((item) => (
              <Row
                key={item.id}
                item={item}
                onTag={setTag}
                onEdit={() => setEditing(item)}
                onDelete={() => setDeleting(item)}
                onFavorite={() => change(() => engine.favoriteInbox(item.id, !item.favorite))}
              />
            ))}
            {data.length === 200 && <li className="py-3 text-center text-faint">{t("inbox.limit")}</li>}
          </ul>
        ) : filtered ? (
          <Empty title={t("inbox.noMatch")} body={t("inbox.noMatchBody")}>
            <Button variant="secondary" onClick={reset}>{t("inbox.showAll")}</Button>
          </Empty>
        ) : <div className="mt-7"><Empty title={t("inbox.empty")} body={t("inbox.emptyBody")} /></div>}

      {editing && <Editor item={editing} onClose={() => setEditing(null)} />}
      <Confirm
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        onConfirm={() => deleting && change(() => engine.deleteInbox(deleting.id))}
        title={t("inbox.deleteTitle")}
        body={t(deleting?.kind === "file" ? "inbox.deleteFileBody" : "inbox.deleteBody")}
      />
    </>
  );
}

function Tag({ name, count, on, onClick }: { name: string; count?: number; on?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={cx("h-7 rounded-md px-2 text-[13px] font-medium", on ? "bg-tone text-ink" : "bg-raised text-dim hover:text-text")}
    >
      #{name}{count !== undefined && count > 1 && <span className="ml-1.5 opacity-70">{count}</span>}
    </button>
  );
}

function Composer({ onSaved }: { onSaved: () => void }) {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const changed = useApp((s) => s.changed);
  const draft = useApp((s) => s.draft);
  const [text, setText] = useState("");
  const [snippet, setSnippet] = useState(false);
  const [target, setTarget] = useState("here");
  const devices = useApp((s) => s.devices).filter((d) => !d.paused && !d.forgotUs);
  const chosen = target === "all" || devices.some((d) => d.id === target) ? target : "here";
  const [busy, setBusy] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = field.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 260)}px`;
  }, [text, snippet]);

  // Text shared from another app on the phone.
  useEffect(() => {
    if (!draft) return;
    setText(draft);
    useApp.setState({ draft: "" });
  }, [draft]);

  async function save() {
    if (!text.trim() || busy) return;
    setBusy(true);
    const saved = await attempt(async () => {
      const item = await engine.addInbox(text, snippet, []);
      const ids = chosen === "here" ? [] : chosen === "all" ? devices.map((d) => d.id) : [chosen];
      if (ids.length) await engine.sendInbox(item.id, ids);
    });
    setBusy(false);
    if (!saved) return;
    setText("");
    setSnippet(false);
    changed("inbox");
    onSaved();
    if (!isPhone) field.current?.focus();
  }

  return (
    <form
      onSubmit={(e) => { e.preventDefault(); void save(); }}
      className="rounded-panel border border-line bg-surface focus-within:border-tone-ink"
    >
      <textarea
        ref={field}
        // On a phone this would open the keyboard over half the screen.
        autoFocus={!isPhone}
        rows={2}
        value={text}
        aria-label={t("inbox.placeholder")}
        placeholder={t(snippet ? "inbox.placeholderSnippet" : "inbox.placeholder")}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); void save(); } }}
        className={cx("block w-full resize-none bg-transparent px-5 pt-4 pb-1 outline-none focus-visible:outline-none", snippet ? "font-mono text-[13px]" : "text-[15px]")}
      />
      <div className="flex flex-wrap items-center gap-3 px-3 pb-3 pl-5">
        <div className="flex items-center gap-2.5 text-dim">
          <Switch label={t("inbox.snippet")} checked={snippet} onChange={setSnippet} />
          <span aria-hidden>{t("inbox.snippet")}</span>
        </div>
        <div className="ml-auto flex items-center gap-3">
          <span className="text-[13px] text-faint max-[820px]:hidden">{t("inbox.addHint")}</span>
        {devices.length > 0 && (
          <Select
            label={t("share.target")}
            value={chosen}
            onChange={setTarget}
            options={[
              { value: "here", label: t("share.here") },
              ...devices.map((d) => ({ value: d.id, label: d.name })),
              ...(devices.length > 1 ? [{ value: "all", label: t("share.all") }] : []),
            ]}
          />
        )}
        <Button type="submit" disabled={!text.trim() || busy}>{t(chosen === "here" ? "inbox.add" : "transfer.send")}</Button>
        </div>
      </div>
    </form>
  );
}

interface RowProps { item: InboxItem; onTag: (tag: string) => void; onEdit: () => void; onDelete: () => void; onFavorite: () => void }

function Row({ item, onTag, onEdit, onDelete, onFavorite }: RowProps) {
  const { t, when } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const [open, setOpen] = useState(false);
  const long = item.kind !== "link" && (item.body.length > 480 || item.body.split("\n", 8).length > 7);
  const link = item.kind === "link" ? splitLink(item.body) : null;

  return (
    <li className="rounded-list bg-surface py-3 pr-3 pl-4">
      <div className="flex items-start gap-3 phone:flex-col phone:gap-1">
        <div className="max-w-full min-w-0 flex-1 pt-1 phone:w-full">
          {link ? (
            <button
              type="button"
              title={item.body}
              onClick={() => void attempt(() => engine.openInboxLink(item.id))}
              className="block max-w-full truncate rounded text-left hover:underline"
            >
              <span className="font-semibold text-tone-ink">{link.host}</span><span className="text-dim">{link.rest}</span>
            </button>
          ) : item.kind === "file" ? (
            <p className="flex items-center gap-2.5 font-semibold"><File className="size-4 shrink-0 text-tone-ink" aria-hidden /><span className="truncate">{item.body}</span></p>
          ) : item.kind === "snippet" ? (
            <pre data-selectable className={cx("overflow-x-auto rounded-control bg-bg px-3.5 py-2.5 font-mono text-[13px]", !open && long && "max-h-44 overflow-y-hidden")}>{item.body}</pre>
          ) : (
            <p data-selectable className={cx("break-words whitespace-pre-wrap", !open && "line-clamp-7")}>{item.body}</p>
          )}
        </div>
        <div className="flex">
          {link && <IconButton label={t("inbox.open")} onClick={() => void attempt(() => engine.openInboxLink(item.id))}><ExternalLink /></IconButton>}
          <IconButton label={t("common.copy")} onClick={() => void attempt(() => engine.copyInbox(item.id), t("clipboard.copied"))}><Copy /></IconButton>
          {item.kind === "file" ? item.transferId && (
            <IconButton label={t("transfer.show")} onClick={() => item.transferId && void attempt(() => engine.showTransfer(item.transferId ?? ""))}><FolderOpen /></IconButton>
          ) : <SendMenu onSend={(ids) => void attempt(() => engine.sendInbox(item.id, ids))} />}
          <IconButton label={t(item.favorite ? "inbox.unfavorite" : "inbox.favorite")} on={item.favorite} onClick={onFavorite}>
            <Star fill={item.favorite ? "currentColor" : "none"} />
          </IconButton>
          {item.kind !== "file" && <IconButton label={t("common.edit")} onClick={onEdit}><Pencil /></IconButton>}
          <IconButton label={t("common.delete")} onClick={onDelete}><Trash2 /></IconButton>
        </div>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-2 text-[13px] text-faint">
        <Origin device={item.sourceDevice} /><span className="mr-1">{when(item.createdAt)}</span>
        {item.tags.map((name) => <Tag key={name} name={name} onClick={() => onTag(name)} />)}
        <Deliveries item={item} />
        {long && (
          <button type="button" className="rounded font-medium text-dim hover:text-text" onClick={() => setOpen(!open)}>
            {t(open ? "clipboard.less" : "clipboard.more")}
          </button>
        )}
      </div>
    </li>
  );
}

/** Where copies went, or are waiting to go. */
function Deliveries({ item }: { item: InboxItem }) {
  const { t } = useI18n();
  const devices = useApp((s) => s.devices);
  return item.deliveries.map(({ deviceId, state }) => {
    const device = devices.find((d) => d.id === deviceId);
    return device && (
      <span key={deviceId} data-tone={device.color} className={state === "delivered" ? "text-tone-ink" : "text-dim"}>
        {t(device.online && device.outdated && state === "waiting" ? "share.outdated" : `share.${state}`, { name: device.name })}
      </span>
    );
  });
}

function Editor({ item, onClose }: { item: InboxItem; onClose: () => void }) {
  const { t } = useI18n();
  const attempt = useApp((s) => s.attempt);
  const changed = useApp((s) => s.changed);
  const [body, setBody] = useState(item.body);
  const [tags, setTags] = useState(item.tags.join(" "));
  async function save() {
    if (await attempt(() => engine.updateInbox(item.id, body, parseTags(tags)))) {
      changed("inbox");
      onClose();
    }
  }
  return (
    <Modal open onClose={onClose} title={t("inbox.editTitle")}>
      <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <label className="block">
          <span className="mb-1.5 block font-medium">{t("inbox.editText")}</span>
          <textarea rows={7} value={body} onChange={(e) => setBody(e.target.value)} className={cx(inputClass, "resize-none bg-bg py-2.5", item.kind === "snippet" && "font-mono text-[13px]")} />
        </label>
        <label className="mt-4 block">
          <span className="mb-1.5 block font-medium">{t("inbox.editTags")}</span>
          <input value={tags} onChange={(e) => setTags(e.target.value)} className={cx(inputClass, "h-10 bg-bg")} />
        </label>
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="secondary" onClick={onClose}>{t("common.cancel")}</Button>
          <Button type="submit" disabled={!body.trim()}>{t("common.save")}</Button>
        </div>
      </form>
    </Modal>
  );
}
