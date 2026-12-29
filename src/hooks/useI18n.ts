import { useApp } from "@/stores/app";

export const useI18n = () => useApp((s) => s.i18n);
