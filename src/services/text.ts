/** "work, #Home  trip" becomes ["work", "home", "trip"]. The engine checks again. */
export function parseTags(input: string): string[] {
  const words = input.split(/[\s,;]+/).map((w) => w.replace(/^#+/, "").toLowerCase());
  return [...new Set(words.filter(Boolean))];
}

/** Host and path of a web address, for display. */
export function splitLink(address: string): { host: string; rest: string } {
  try {
    const url = new URL(address);
    const rest = `${url.pathname}${url.search}${url.hash}`;
    return { host: url.host.replace(/^www\./, ""), rest: rest === "/" ? "" : rest };
  } catch {
    return { host: address, rest: "" };
  }
}
