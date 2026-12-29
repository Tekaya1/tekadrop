import { useState } from "react";
import { ColorPicker } from "@/components/common";
import { Logo } from "@/components/Logo";
import { Toasts } from "@/components/Toasts";
import { Button, inputClass, Segmented } from "@/components/ui";
import { translator } from "@/i18n";
import { useApp } from "@/stores/app";
import type { AppInfo, DeviceColor, Language } from "@/types";

export function Welcome({ info }: { info: AppInfo }) {
  const [language, setLanguage] = useState<Language>(navigator.language.toLowerCase().startsWith("fr") ? "fr" : "en");
  const [name, setName] = useState(info.settings.deviceName);
  const [color, setColor] = useState<DeviceColor>(info.settings.deviceColor);
  const patchSettings = useApp((s) => s.patchSettings);
  const { t } = translator(language);

  return (
    <div data-tone={color} lang={language} className="flex h-full overflow-y-auto bg-bg">
      <form
        className="m-auto w-full max-w-md px-6 py-8"
        onSubmit={(e) => {
          e.preventDefault();
          void patchSettings({ deviceName: name, deviceColor: color, language, welcomed: true });
        }}
      >
        <Logo size={56} />
        <h1 className="mt-6">{t("welcome.title")}</h1>
        <p className="mt-2 text-dim">{t("welcome.body")}</p>
        <label className="mt-7 block">
          <span className="mb-1.5 block font-medium">{t("welcome.name")}</span>
          <input autoFocus required maxLength={40} value={name} onChange={(e) => setName(e.target.value)} className={`${inputClass} h-11 text-base`} />
        </label>
        <div className="mt-5 flex flex-wrap justify-between gap-5">
          <div>
            <p className="mb-1.5 font-medium">{t("welcome.color")}</p>
            <ColorPicker value={color} onChange={setColor} />
          </div>
          <div>
            <p className="mb-1.5 font-medium">{t("welcome.language")}</p>
            <Segmented
              label={t("welcome.language")}
              value={language}
              onChange={setLanguage}
              options={[{ value: "en", label: "English" }, { value: "fr", label: "Français" }]}
            />
          </div>
        </div>
        <Button type="submit" disabled={!name.trim()} className="mt-8 h-11 w-full text-base">{t("welcome.start")}</Button>
        <p className="mt-4 text-center text-faint">{t("welcome.privacy")}</p>
      </form>
      <Toasts />
    </div>
  );
}
