export const LOYALTY = ["Newcomer", "Regular", "Devoted", "Veteran", "Legend"];
/** A channel loyalty rank from Regular up (docs/PROGRESSION.md section 5): one chevron per rank. Newcomers show nothing. */
export function LoyaltyMark({ rank, named = false }: { rank?: number | null; named?: boolean }) {
  const name = rank ? LOYALTY[rank] : undefined;
  if (!rank || !name) return null;
  const label = `${name}: loyalty rank in this channel`;
  return <span className="badge loyalty-mark" title={label}>
    <svg width="12" height="14" viewBox="0 0 12 14" aria-hidden="true" focusable="false">
      {Array.from({ length: rank }, (_, i) => <path key={i} d={`M1 ${4 + (4 - rank) * 1.5 + i * 3}l5-3 5 3`} />)}
    </svg>
    {named ? name : <span className="sr-only">{label}</span>}
  </span>;
}
