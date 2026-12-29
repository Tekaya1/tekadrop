/** A T made of a cable and a drop. The drop has this device's colour. */
export function Logo({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="180 180 664 664" fill="none" aria-hidden>
      <path d="M292 292H732" stroke="var(--dim)" strokeWidth="120" strokeLinecap="round" />
      <path d="M512 404C564 500 660 574 660 684A148 148 0 1 1 364 684C364 574 460 500 512 404Z" fill="var(--tone)" />
    </svg>
  );
}
