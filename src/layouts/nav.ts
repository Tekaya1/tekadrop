import { ArrowLeftRight, Clipboard, History, Inbox, LayoutGrid, MonitorSmartphone, SlidersHorizontal, type LucideIcon } from "lucide-react";
import type { Page } from "@/stores/app";

export const NAV: { page: Page; icon: LucideIcon }[] = [
  { page: "overview", icon: LayoutGrid },
  { page: "transfer", icon: ArrowLeftRight },
  { page: "clipboard", icon: Clipboard },
  { page: "inbox", icon: Inbox },
  { page: "devices", icon: MonitorSmartphone },
  { page: "history", icon: History },
  { page: "settings", icon: SlidersHorizontal },
];
