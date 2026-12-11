import { AnalyticsHead, Content } from "../../../../components/StudioAnalytics";
import { rangeDays } from "../../../../lib/analytics";

/** Creator Studio → Analytics → Content: views of past broadcasts, Highlights, clips and Beacons. */
export default async function AnalyticsContent({ searchParams }: { searchParams: Promise<{ days?: string }> }) {
  const days = rangeDays((await searchParams).days);
  return <><AnalyticsHead tab="/content" days={days} /><Content days={days} /></>;
}
