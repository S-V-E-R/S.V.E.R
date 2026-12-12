import { AnalyticsHead } from "../../../../components/StudioAnalytics";
import { ViewerAnalytics } from "../../../../components/ViewerAnalytics";
import { rangeDays } from "../../../../lib/analytics";

/** Creator Studio → Analytics → Reach: where viewers come from and whether discovery brings them. */
export default async function AnalyticsReach({ searchParams }: { searchParams: Promise<{ days?: string }> }) {
  const days = rangeDays((await searchParams).days);
  return <><AnalyticsHead tab="/reach" days={days} /><ViewerAnalytics endpoint="/api/me/analytics" days={days} /></>;
}
