import { Check, TriangleAlert, X } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";
import { useApp } from "@/stores/app";

export function Toasts() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismiss);
  const { t } = useI18n();
  return (
    <div aria-live="polite" className="pointer-events-none fixed right-5 bottom-5 z-50 phone:right-3 phone:bottom-20 phone:left-3 phone:max-w-none flex max-w-sm flex-col items-end gap-2">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role={toast.failed ? "alert" : "status"}
          className="appear pointer-events-auto flex items-start gap-2.5 rounded-xl border border-line bg-raised py-2.5 pr-2.5 pl-3.5 font-medium shadow-[0_10px_28px_var(--shade)]"
        >
          {toast.failed
            ? <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger" aria-hidden />
            : <Check className="mt-0.5 size-4 shrink-0 text-tone-ink" aria-hidden />}
          {toast.text}
          <button
            type="button"
            aria-label={t("common.close")}
            onClick={() => dismiss(toast.id)}
            className="ml-1 grid size-5 shrink-0 place-items-center rounded text-faint hover:text-text"
          >
            <X className="size-3.5" />
          </button>
        </div>
      ))}
    </div>
  );
}
