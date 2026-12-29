import { Component, type ReactNode } from "react";
import { useI18n } from "@/hooks/useI18n";
import { Button } from "./ui";

/** Keeps a fault in one part of the interface from emptying the window. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  override render() {
    if (!this.state.failed) return this.props.children;
    return <Failed onRetry={() => this.setState({ failed: false })} />;
  }
}

function Failed({ onRetry }: { onRetry: () => void }) {
  const { t } = useI18n();
  return (
    <div role="alert" className="flex flex-col items-start gap-4 p-6">
      <p>{t("error.page")}</p>
      <Button onClick={onRetry}>{t("common.retry")}</Button>
    </div>
  );
}
