import { describe, expect, it } from "vitest";
import { parseTags, splitLink } from "@/services/text";
import { en, type Key } from "./en";
import { fr } from "./fr";
import { translator } from ".";

const names = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("translations", () => {
  it("use the same parameters in both languages", () => {
    for (const key of Object.keys(en) as Key[]) expect(names(fr[key]), key).toEqual(names(en[key]));
  });
  it("follow the plural rules of each language", () => {
    expect(translator("en").n("common.files", 0)).toBe("0 files");
    expect(translator("fr").n("common.files", 0)).toBe("0 fichier");
    expect(translator("en").n("common.files", 1)).toBe("1 file");
  });
  it("format sizes", () => {
    expect(translator("en").bytes(0)).toBe("0\u00a0B");
    expect(translator("en").bytes(1536)).toBe("1.5\u00a0KB");
    expect(translator("fr").bytes(1536)).toBe("1,5\u00a0Ko");
    expect(translator("en").bytes(500 * 1024 ** 3)).toBe("500\u00a0GB");
  });
  it("format durations", () => {
    const { duration } = translator("en");
    expect([0, 59.4, 200, 7500].map(duration)).toEqual(["0 s", "59 s", "3 min 20 s", "2 h 5 min"]);
  });
  it("shorten recent dates", () => {
    const now = new Date(2026, 0, 1, 10, 0);
    const { when } = translator("en");
    expect(when(new Date(2026, 0, 1, 9, 5).getTime(), now)).toBe("09:05");
    expect(when(new Date(2025, 11, 31, 23, 5).getTime(), now)).toBe("Yesterday 23:05");
    expect(when(new Date(2025, 11, 30).getTime(), now)).toBe("30 Dec 2025");
  });
});

describe("text", () => {
  it("reads tags however they are typed", () => {
    expect(parseTags(" #Work, home;work  ##x ")).toEqual(["work", "home", "x"]);
  });
  it("splits links for display", () => {
    expect(splitLink("https://www.example.com/")).toEqual({ host: "example.com", rest: "" });
    expect(splitLink("https://a.tn/b?c=1")).toEqual({ host: "a.tn", rest: "/b?c=1" });
    expect(splitLink("oops")).toEqual({ host: "oops", rest: "" });
  });
});
