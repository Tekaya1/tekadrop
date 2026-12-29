/** Always dark on white: many cameras cannot read the reverse. */
export function QrCode({ cells, label }: { cells: boolean[]; label: string }) {
  const size = Math.sqrt(cells.length);
  const path = cells.map((dark, i) => (dark ? `M${i % size} ${Math.floor(i / size)}h1v1h-1z` : "")).join("");
  return (
    <svg role="img" aria-label={label} viewBox={`-4 -4 ${size + 8} ${size + 8}`} shapeRendering="crispEdges" className="block w-full rounded-control bg-white">
      <path d={path} fill="#000" />
    </svg>
  );
}
