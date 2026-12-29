// Building blocks, in the shadcn/ui manner: Radix behaviour, our own look.
import { Search, X } from "lucide-react";
import { AlertDialog, Dialog, DropdownMenu, Select as RadixSelect, Switch as RadixSwitch, Tooltip } from "radix-ui";
import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";
import { Check, ChevronDown } from "lucide-react";
import { useI18n } from "@/hooks/useI18n";

export const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(" ");

const variants = {
  primary: "bg-tone text-ink hover:brightness-108 active:brightness-95",
  secondary: "bg-raised text-text hover:bg-line",
  quiet: "text-dim hover:bg-raised hover:text-text",
  danger: "bg-danger text-ink hover:brightness-108 [[data-theme=light]_&]:text-white",
};

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: keyof typeof variants;
  ref?: Ref<HTMLButtonElement>;
}
export function Button({ variant = "primary", className, ...props }: ButtonProps) {
  return (
    <button
      type="button"
      className={cx(
        "inline-flex h-9 phone:h-11 shrink-0 items-center justify-center gap-2 rounded-control px-3.5 font-semibold whitespace-nowrap transition-[background-color,filter,color] duration-100",
        "disabled:pointer-events-none disabled:bg-raised disabled:text-faint [&_svg]:size-4",
        variants[variant],
        className,
      )}
      {...props}
    />
  );
}

/** A button with only an icon. The label is read aloud and shown on hover. */
export function IconButton({ label, className, on, ref, ...props }: ButtonProps & { label: string; on?: boolean }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>
        <button
          ref={ref}
          type="button"
          aria-label={label}
          aria-pressed={on}
          className={cx(
            "grid size-8 shrink-0 phone:size-10 place-items-center rounded-control transition-colors duration-100 hover:bg-raised hover:text-text [&_svg]:size-4",
            on ? "text-tone-ink" : "text-faint",
            className,
          )}
          {...props}
        />
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content sideOffset={4} className="z-50 rounded-md bg-text px-2 py-1 text-xs font-medium text-bg">
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export const inputClass =
  "w-full rounded-control border border-line bg-surface px-3 text-text outline-none focus:border-tone-ink focus-visible:outline-none";

export function SearchField({ value, onChange, label }: { value: string; onChange: (v: string) => void; label: string }) {
  const { t } = useI18n();
  return (
    <div className="relative min-w-44 flex-1">
      <Search className="pointer-events-none absolute top-2.5 left-3 size-4 text-faint" aria-hidden />
      <input
        type="text"
        role="searchbox"
        aria-label={label}
        placeholder={label}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className={cx(inputClass, "h-9 px-9")}
      />
      {value && (
        <button
          type="button"
          aria-label={t("common.clearSearch")}
          onClick={() => onChange("")}
          className="absolute top-1.5 right-1.5 grid size-6 place-items-center rounded-md text-faint hover:text-text"
        >
          <X className="size-4" />
        </button>
      )}
    </div>
  );
}

export interface Option<T extends string> { value: T; label: string }

export function Select<T extends string>(p: { label: string; value: T; options: Option<T>[]; onChange: (v: T) => void }) {
  return (
    <RadixSelect.Root value={p.value} onValueChange={(v) => p.onChange(v as T)}>
      <RadixSelect.Trigger
        aria-label={p.label}
        className="inline-flex h-9 shrink-0 items-center gap-2 rounded-control border border-line bg-surface px-3 font-medium hover:bg-raised"
      >
        <RadixSelect.Value />
        <ChevronDown className="size-4 text-faint" aria-hidden />
      </RadixSelect.Trigger>
      <RadixSelect.Portal>
        <RadixSelect.Content position="popper" sideOffset={5} align="end" className={menuClass}>
          <RadixSelect.Viewport>
            {p.options.map((o) => (
              <RadixSelect.Item key={o.value} value={o.value} className={menuItemClass}>
                <RadixSelect.ItemText>{o.label}</RadixSelect.ItemText>
                <RadixSelect.ItemIndicator className="ml-auto">
                  <Check className="size-4 text-tone-ink" />
                </RadixSelect.ItemIndicator>
              </RadixSelect.Item>
            ))}
          </RadixSelect.Viewport>
        </RadixSelect.Content>
      </RadixSelect.Portal>
    </RadixSelect.Root>
  );
}

const menuClass = "appear z-50 min-w-44 rounded-xl border border-line bg-surface p-1 shadow-[0_12px_32px_var(--shade)]";
const menuItemClass =
  "flex h-9 phone:h-11 cursor-default items-center gap-3 rounded-lg px-3 outline-none data-[highlighted]:bg-raised [&_svg]:size-4";

export function Menu({ trigger, items }: { trigger: ReactNode; items: { label: string; onSelect: () => void }[] }) {
  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger asChild>{trigger}</DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content sideOffset={5} align="end" className={menuClass}>
          {items.map((item) => (
            <DropdownMenu.Item key={item.label} onSelect={item.onSelect} className={menuItemClass}>
              {item.label}
            </DropdownMenu.Item>
          ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** A few choices side by side, exactly one chosen. */
export function Segmented<T extends string>(p: { label: string; value: T; options: Option<T>[]; onChange: (v: T) => void }) {
  return (
    <div role="group" aria-label={p.label} className="inline-flex shrink-0 rounded-control bg-raised p-0.5">
      {p.options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={o.value === p.value}
          onClick={() => p.onChange(o.value)}
          className={cx(
            "h-8 rounded-[7px] px-3 font-medium transition-colors duration-100",
            o.value === p.value ? "bg-tone text-ink" : "text-dim hover:text-text",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Switch(p: { label: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <RadixSwitch.Root
      aria-label={p.label}
      checked={p.checked}
      disabled={p.disabled}
      onCheckedChange={p.onChange}
      className="h-6 w-10 shrink-0 rounded-full bg-line p-0.5 transition-colors disabled:opacity-50 data-[state=checked]:bg-tone"
    >
      <RadixSwitch.Thumb className="block size-5 rounded-full bg-text transition-transform data-[state=checked]:translate-x-4 data-[state=checked]:bg-ink [[data-theme=light]_&]:bg-white [[data-theme=light]_&]:data-[state=checked]:bg-ink" />
    </RadixSwitch.Root>
  );
}

export const overlayClass = "fixed inset-0 z-40 bg-shade";
export const dialogClass =
  "appear fixed top-1/2 left-1/2 z-40 w-[calc(100vw-48px)] phone:w-[calc(100vw-24px)] -translate-x-1/2 -translate-y-1/2 rounded-panel border border-line bg-surface p-6 phone:p-5 outline-none";

export function Modal(p: { open: boolean; wide?: boolean; onClose: () => void; title: string; children: ReactNode }) {
  return (
    <Dialog.Root open={p.open} onOpenChange={(open) => !open && p.onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={overlayClass} />
        <Dialog.Content aria-describedby={undefined} className={cx(dialogClass, p.wide ? "max-w-3xl" : "max-w-xl", "max-h-[calc(100vh-32px)] overflow-y-auto")}>
          <Dialog.Title className="mb-4 text-lg font-semibold">{p.title}</Dialog.Title>
          {p.children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Asks before something that cannot be undone. */
export function Confirm(p: { open: boolean; onClose: () => void; onConfirm: () => void; title: string; body: string; action?: string }) {
  const { t } = useI18n();
  return (
    <AlertDialog.Root open={p.open} onOpenChange={(open) => !open && p.onClose()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={overlayClass} />
        <AlertDialog.Content className={cx(dialogClass, "max-w-sm")}>
          <AlertDialog.Title className="text-lg font-semibold">{p.title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-1.5 text-dim">{p.body}</AlertDialog.Description>
          <div className="mt-6 flex justify-end gap-2">
            <AlertDialog.Cancel asChild>
              <Button variant="secondary">{t("common.cancel")}</Button>
            </AlertDialog.Cancel>
            <AlertDialog.Action asChild>
              <Button variant="danger" onClick={p.onConfirm}>{p.action ?? t("common.delete")}</Button>
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
