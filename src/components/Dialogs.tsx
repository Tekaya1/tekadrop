import { AlertDialog } from "radix-ui";
import { useI18n } from "@/hooks/useI18n";
import { engine } from "@/services/engine";
import { isPhone } from "@/services/transport";
import { useApp } from "@/stores/app";
import { Button, Confirm, cx, dialogClass, overlayClass } from "./ui";

/** Questions that can come up on any page. */
export function Dialogs() {
  const { t } = useI18n();
  const closeAsked = useApp((s) => s.closeAsked);
  const attempt = useApp((s) => s.attempt);
  return (
    <>
      <OfferDialog />
      <Confirm
        open={closeAsked}
        onClose={() => useApp.setState({ closeAsked: false })}
        onConfirm={() => void attempt(engine.quit)}
        title={t("close.title")}
        body={t("close.body")}
        action={t("close.quit")}
      />
    </>
  );
}

function OfferDialog() {
  const { t, n, bytes } = useI18n();
  const offer = useApp((s) => s.live.find((x) => x.direction === "received" && x.state === "asking"));
  const color = useApp((s) => s.devices.find((d) => d.id === offer?.peerId)?.color);
  const attempt = useApp((s) => s.attempt);
  const go = useApp((s) => s.go);
  if (!offer) return null;
  const answer = (accept: boolean) =>
    void attempt(async () => {
      await engine.answerTransfer(offer.id, accept);
      if (accept) go("transfer");
    });
  return (
    <AlertDialog.Root open key={offer.id}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={overlayClass} />
        {/* Escape would be an answer given by accident. */}
        <AlertDialog.Content data-tone={color} onEscapeKeyDown={(e) => e.preventDefault()} className={cx(dialogClass, "max-w-md")}>
          <AlertDialog.Title className="flex items-start gap-3 text-lg font-semibold">
            <span className="mt-2 size-3 shrink-0 rounded-full bg-tone" />{t("offer.title", { name: offer.peerName })}
          </AlertDialog.Title>
          <div className="mt-4 rounded-list bg-raised px-4 py-3">
            <p className="font-semibold break-words">{offer.name}{offer.roots > 1 && ` +${offer.roots - 1}`}</p>
            <p className="text-dim">{n("common.files", offer.files)}, {bytes(offer.bytes)}</p>
          </div>
          <AlertDialog.Description className="mt-3 text-dim">{t(isPhone ? "phone.offerBody" : "offer.body")}</AlertDialog.Description>
          <div className="mt-6 flex justify-end gap-2 phone:*:flex-1">
            <Button variant="secondary" onClick={() => answer(false)}>{t("offer.decline")}</Button>
            <Button onClick={() => answer(true)}>{t("offer.accept")}</Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
