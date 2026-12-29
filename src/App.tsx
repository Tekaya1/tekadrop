import { useEffect } from "react";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { Button } from "@/components/ui";
import { useI18n } from "@/hooks/useI18n";
import { AppLayout } from "@/layouts/AppLayout";
import { Welcome } from "@/pages/Welcome";
import { connectApp, useApp } from "@/stores/app";

export function App() {
  const info = useApp((s) => s.info);
  const failed = useApp((s) => s.failed);
  const load = useApp((s) => s.load);
  const { t } = useI18n();
  useEffect(connectApp, []);

  if (failed)
    return (
      <div role="alert" className="mx-auto flex h-full max-w-sm flex-col items-start justify-center gap-4">
        <p>{t("error.database")}</p>
        <Button onClick={() => void load()}>{t("common.retry")}</Button>
      </div>
    );
  if (!info) return null;
  return info.settings.welcomed ? <ErrorBoundary><AppLayout /></ErrorBoundary> : <Welcome info={info} />;
}
