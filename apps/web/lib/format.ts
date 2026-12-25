export const dollars = (cents: number) => `$${(cents / 100).toFixed(2)}`;
export const when = (iso: string) => new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
