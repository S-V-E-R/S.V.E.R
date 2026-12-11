import { AnalyticsHead, Overview } from "../../../components/StudioAnalytics";
import { rangeDays } from "../../../lib/analytics";

/** Creator Studio → Analytics → Overview (docs/ANALYTICS.md): the streamer's own channel, totals only. */
export default async function StudioAnalytics({ searchParams }: { searchParams: Promise<{ days?: string }> }) {
  const days = rangeDays((await searchParams).days);
  return <><AnalyticsHead tab="" days={days} /><Overview days={days} /></>;
}
