import { Command } from "cmdk";
import { ClipboardPlus, FilePlus, FolderPlus, Link2, NotebookPen, Power, SunMoon } from "lucide-react";
import { useState } from "react";
import { useDebounced } from "@/hooks/useDebounced";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { NAV } from "@/layouts/nav";
import { engine } from "@/services/engine";
import { isLight, useApp } from "@/stores/app";
import type { InboxItem } from "@/types";

const itemClass =
  "flex h-10 cursor-default items-center gap-3 rounded-lg px-3 data-[selected=true]:bg-raised [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-dim";
const groupClass = "p-1.5 [&_[cmdk-group-heading]]:px-3 [&_[cmdk-group-heading]]:py-1.5 [&_[cmdk-group-heading]]:text-xs [&_[cmdk-group-heading]]:text-faint";

export function CommandBar() {
  const open = useApp((s) => s.commandOpen);
  const setOpen = useApp((s) => s.setCommandOpen);
  const { t } = useI18n();
  return (
    <Command.Dialog
      open={open}
      onOpenChange={setOpen}
      label={t("nav.command")}
      overlayClassName="fixed inset-0 z-40 bg-shade"
      contentClassName="appear fixed top-[14vh] left-1/2 z-40 w-[calc(100vw-48px)] max-w-xl -translate-x-1/2 overflow-hidden rounded-panel border border-line bg-surface shadow-[0_24px_60px_var(--shade)]"
    >
      {open && <Content />}
    </Command.Dialog>
  );
}

function Content() {
  const { t } = useI18n();
  const app = useApp.getState();
  const [query, setQuery] = useState("");
  const settled = useDebounced(query.trim());
  const { data } = useEngine<InboxItem[]>(
    "inbox",
    () => (settled.length < 2 ? Promise.resolve([]) : engine.inbox({ query: settled, kind: null, tag: null, favorites: false })),
    settled,
  );
  const run = (action: () => void) => () => {
    app.setCommandOpen(false);
    action();
  };
  const pick = (choose: () => Promise<boolean>) =>
    run(() => void app.attempt(async () => { if (await choose()) app.go("transfer"); }));
  const theme = useApp((s) => s.info?.settings.theme ?? "dark");

  return (
    <>
      <Command.Input
        value={query}
        onValueChange={setQuery}
        placeholder={t("command.placeholder")}
        className="h-14 w-full border-b border-line bg-transparent px-5 text-base outline-none focus-visible:outline-none"
      />
      <Command.List className="max-h-[50vh] overflow-y-auto">
        {!data?.length && <Command.Empty className="px-5 py-6 text-dim">{t("command.none")}</Command.Empty>}
        <Command.Group heading={t("command.go")} className={groupClass}>
          {NAV.map(({ page, icon: Icon }) => (
            <Command.Item key={page} value={t(`nav.${page}`)} onSelect={run(() => app.go(page))} className={itemClass}>
              <Icon aria-hidden />{t(`nav.${page}`)}
            </Command.Item>
          ))}
        </Command.Group>
        <Command.Group heading={t("command.actions")} className={groupClass}>
          <Command.Item value={t("pair.title")} onSelect={run(() => app.setPairingOpen(true))} className={itemClass}>
            <Link2 aria-hidden />{t("pair.title")}
          </Command.Item>
          <Command.Item value={t("transfer.files")} onSelect={pick(engine.pickFiles)} className={itemClass}>
            <FilePlus aria-hidden />{t("transfer.files")}
          </Command.Item>
          <Command.Item value={t("transfer.folder")} onSelect={pick(engine.pickFolders)} className={itemClass}>
            <FolderPlus aria-hidden />{t("transfer.folder")}
          </Command.Item>
          <Command.Item
            value={t("clipboard.save")}
            className={itemClass}
            onSelect={run(() => void app.attempt(async () => {
              await engine.saveClipboard();
              app.changed("clipboard");
            }, t("clipboard.saved")))}
          >
            <ClipboardPlus aria-hidden />{t("clipboard.save")}
          </Command.Item>
          <Command.Item
            value={t("command.toggleTheme")}
            className={itemClass}
            onSelect={run(() => void app.patchSettings({ theme: isLight(theme) ? "dark" : "light" }))}
          >
            <SunMoon aria-hidden />{t("command.toggleTheme")}
          </Command.Item>
          <Command.Item value={t("command.quit")} onSelect={run(() => void app.attempt(engine.askQuit))} className={itemClass}>
            <Power aria-hidden />{t("command.quit")}
          </Command.Item>
        </Command.Group>
        {data && data.length > 0 && (
          <Command.Group heading={t("command.inbox")} forceMount className={groupClass}>
            {data.slice(0, 6).map((item) => (
              <Command.Item
                key={item.id}
                value={item.id}
                forceMount
                className={itemClass}
                onSelect={run(() => { app.setInboxQuery(settled); app.go("inbox"); })}
              >
                <NotebookPen aria-hidden /><span className="truncate">{item.body}</span>
              </Command.Item>
            ))}
          </Command.Group>
        )}
      </Command.List>
    </>
  );
}
