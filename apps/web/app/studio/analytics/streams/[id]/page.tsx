import { StreamAnalytics } from "../../../../../components/StudioAnalytics";

/** Creator Studio → Analytics → one stream, minute by minute (the owner's own streams only). */
export default async function AnalyticsStream({ params }: { params: Promise<{ id: string }> }) {
  return <StreamAnalytics id={(await params).id} />;
}
