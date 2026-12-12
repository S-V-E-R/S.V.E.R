import { AnalyticsHead, Audience } from "../../../../components/StudioAnalytics";
import { rangeDays } from "../../../../lib/analytics";

/** Creator Studio → Analytics → Audience: devices, countries, ages and when viewers are here, as totals. */
export default async function AnalyticsAudience({ searchParams }: { searchParams: Promise<{ days?: string }> }) {
  const days = rangeDays((await searchParams).days);
  return <><AnalyticsHead tab="/audience" days={days} /><Audience days={days} /></>;
}
