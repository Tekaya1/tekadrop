import { useEffect, useState, type ReactNode } from "react";
import { PageHeader } from "@/components/common";
import { Button, Confirm, Segmented, Select, Switch } from "@/components/ui";
import { useEngine } from "@/hooks/useEngine";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";

const KEEP = ["50", "100", "250", "500", "1000"] as const;

export function Settings() {
  const { t, bytes } = useI18n();
  const info = useApp((s) => s.info);
  const { patchSettings, attempt, changed, notify, load } = useApp.getState();
  const storage = useEngine("storage", engine.storage);
  const network = useEngine("nearby", engine.network);
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [clearing, setClearing] = useState<"clipboard" | "inbox" | "transfers" | null>(null);

  useEffect(() => {
    if (isPhone) return;
    void attempt(async () => setAutostart(await engine.autostart()));
  }, [attempt]);
  if (!info) return null;
  const { settings } = info;

  const changeFolder = () => void attempt(async () => {
    if (!(await engine.chooseDownloadDir())) return;
    await load();
    changed("storage");
    notify(t("settings.downloadChanged"));
  });
  const toggleAutostart = (enabled: boolean) => void attempt(async () => {
    await engine.setAutostart(enabled);
    // Show what the system really has, not what was asked.
    setAutostart(await engine.autostart());
  });
  const clear = () => void attempt(async () => {
    if (clearing === "clipboard") await engine.clearClipboard();
    if (clearing === "inbox") await engine.clearInbox();
    if (clearing === "transfers") await engine.clearTransfers();
    if (clearing) changed(clearing);
  }, t("settings.cleared"));
  const keep = KEEP.find((k) => Number(k) === settings.clipboardKeep) ?? "100";

  return (
    <>
      <PageHeader title={t("nav.settings")} />
      <div className="flex flex-col gap-9">
        <Group title={t("settings.appearance")}>
          <Row label={t("settings.theme")}>
            <Segmented
              label={t("settings.theme")}
              value={settings.theme}
              onChange={(theme) => void patchSettings({ theme })}
              options={[
                { value: "dark", label: t("settings.dark") },
                { value: "light", label: t("settings.light") },
                { value: "system", label: t("settings.system") },
              ]}
            />
          </Row>
          <Row label={t("settings.language")}>
            <Segmented
              label={t("settings.language")}
              value={settings.language}
              onChange={(language) => void patchSettings({ language })}
              options={[{ value: "en", label: "English" }, { value: "fr", label: "Français" }]}
            />
          </Row>
        </Group>

        <Group title={t("settings.files")}>
          <Row label={t("settings.download")} hint={info.downloadDir}>
            <Button variant="quiet" onClick={() => void attempt(engine.openDownloadDir)}>{t("settings.open")}</Button>
            {!isPhone && <Button variant="secondary" onClick={changeFolder}>{t("settings.change")}</Button>}
          </Row>
        </Group>

        {isPhone ? <p className="text-dim">{t("phone.running")}</p> : (
        <Group title={t("settings.startup")}>
          <Row label={t("settings.autostart")}>
            <Switch label={t("settings.autostart")} checked={autostart ?? false} disabled={autostart === null} onChange={toggleAutostart} />
          </Row>
          <Row label={t("settings.background")} hint={t("settings.backgroundHint")}>
            <Switch label={t("settings.background")} checked={settings.background} onChange={(background) => void patchSettings({ background })} />
          </Row>
        </Group>
        )}

        <Group title={t("settings.connections")}>
          <Row label={t("settings.discoverable")} hint={t("settings.discoverableHint")}>
            <Switch label={t("settings.discoverable")} checked={settings.discoverable} onChange={(discoverable) => void patchSettings({ discoverable })} />
          </Row>
          <Row label={t("settings.notifications")} hint={t("settings.notificationsHint")}>
            <Switch label={t("settings.notifications")} checked={settings.notifications} onChange={(notifications) => void patchSettings({ notifications })} />
          </Row>
          {network.data && (
            <Row label={t("settings.port")} hint={network.data.running ? t("settings.portHint", { port: network.data.port }) : t("error.network")}>{null}</Row>
          )}
        </Group>

        <Group title={t("settings.privacy")}>
          <Row label={t("share.clipboard")} hint={t(settings.clipboardSync ? "share.clipboardOn" : "share.clipboardOff")}>
            <Switch label={t("share.clipboard")} checked={settings.clipboardSync} onChange={(clipboardSync) => void patchSettings({ clipboardSync })} />
          </Row>
          <Row label={t("share.record")} hint={t("share.recordHint")}>
            <Switch label={t("share.record")} checked={settings.clipboardRecord} onChange={(clipboardRecord) => void patchSettings({ clipboardRecord })} />
          </Row>
          <Row label={t("settings.keep")} hint={t("settings.keepHint")}>
            <Select
              label={t("settings.keep")}
              value={keep}
              onChange={(k) => void patchSettings({ clipboardKeep: Number(k) }).then((ok) => ok && changed("clipboard"))}
              options={KEEP.map((k) => ({ value: k, label: t("settings.keepOption", { count: k }) }))}
            />
          </Row>
          <Row label={t("settings.data")} hint={storage.data && t("settings.dataHint", { size: bytes(storage.data.databaseBytes) })}>
            {!isPhone && <Button variant="quiet" onClick={() => void attempt(engine.openDataDir)}>{t("settings.open")}</Button>}
          </Row>
          <Row label={t("settings.clearClipboard")} hint={t("settings.clearClipboardHint")}>
            <Button variant="secondary" aria-label={t("settings.clearClipboard")} onClick={() => setClearing("clipboard")}>{t("common.delete")}</Button>
          </Row>
          <Row label={t("settings.clearInbox")} hint={t("settings.clearInboxHint")}>
            <Button variant="secondary" aria-label={t("settings.clearInbox")} onClick={() => setClearing("inbox")}>{t("common.delete")}</Button>
          </Row>
          <Row label={t("settings.clearHistory")} hint={t("settings.clearHistoryHint")}>
            <Button variant="secondary" aria-label={t("settings.clearHistory")} onClick={() => setClearing("transfers")}>{t("common.delete")}</Button>
          </Row>
        </Group>

        <p className="text-faint">{t("settings.version", { version: info.version })}</p>
      </div>
      <Confirm
        open={clearing !== null}
        onClose={() => setClearing(null)}
        onConfirm={clear}
        title={t(clearing === "inbox" ? "settings.clearInboxConfirm" : clearing === "transfers" ? "settings.clearHistoryConfirm" : "settings.clearClipboardConfirm")}
        body={t(clearing === "inbox" ? "settings.clearBody" : "settings.clearClipboardBody")}
      />
    </>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section>
      <h2 className="mb-2.5">{title}</h2>
      <div className="rounded-list bg-surface">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: string | undefined; children: ReactNode }) {
  return (
    <div className="flex min-h-15 flex-wrap items-center gap-x-4 gap-y-2 border-b border-line px-5 py-3 last:border-0">
      <div className="min-w-0 flex-1 basis-52">
        <p className="font-medium">{label}</p>
        {hint && <p data-selectable className="break-words text-dim">{hint}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </div>
  );
}
