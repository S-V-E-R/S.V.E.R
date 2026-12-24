import Queue from "./queue";
export default async function Page({ searchParams }: { searchParams: Promise<{ reason?: string; type?: string }> }) {
  const { reason, type } = await searchParams;
  return <Queue reason={reason === "removal_match" ? reason : ""} type={type === "live_stream" || type === "dm_message" ? type : ""} />;
}
