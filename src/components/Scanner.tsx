import { useEffect, useRef, useState } from "react";
import { useI18n } from "@/hooks/useI18n";
import { Button } from "./ui";

/** Reads a QR code with the camera. Pictures stay in memory and are not kept. */
export function Scanner({ onFound, onClose }: { onFound: (text: string) => void; onClose: () => void }) {
  const { t } = useI18n();
  const video = useRef<HTMLVideoElement>(null);
  const [failed, setFailed] = useState(false);
  const found = useRef(onFound);
  found.current = onFound;

  useEffect(() => {
    let active = true;
    let stream: MediaStream | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d", { willReadFrequently: true });

    async function start() {
      const { default: jsQR } = await import("jsqr");
      stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment", width: { ideal: 1280 } } });
      const view = video.current;
      if (!active || !view || !context) return;
      view.srcObject = stream;
      await view.play();
      const look = () => {
        if (!active) return;
        const scale = Math.min(1, 900 / Math.max(view.videoWidth, view.videoHeight, 1));
        canvas.width = Math.round(view.videoWidth * scale);
        canvas.height = Math.round(view.videoHeight * scale);
        if (canvas.width && canvas.height) {
          context.drawImage(view, 0, 0, canvas.width, canvas.height);
          const picture = context.getImageData(0, 0, canvas.width, canvas.height);
          const code = jsQR(picture.data, picture.width, picture.height, { inversionAttempts: "dontInvert" });
          if (code?.data.startsWith("tekadrop://pair/")) {
            found.current(code.data);
            return;
          }
        }
        timer = setTimeout(look, 120);
      };
      look();
    }
    start().catch(() => active && setFailed(true));
    return () => {
      active = false;
      clearTimeout(timer);
      stream?.getTracks().forEach((track) => track.stop());
    };
  }, []);

  return (
    <div className="flex flex-col gap-4">
      {failed ? <p role="alert">{t("phone.noCamera")}</p> : (
        <>
          <p className="text-dim">{t("phone.scanHint")}</p>
          <video ref={video} muted playsInline aria-label={t("phone.scan")} className="aspect-square w-full rounded-list bg-black object-cover" />
        </>
      )}
      <Button variant="secondary" className="h-11" onClick={onClose}>{t("common.cancel")}</Button>
    </div>
  );
}
