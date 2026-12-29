import type { MetadataRoute } from "next";
import { ORIGIN, ROBOTS_ALLOW, ROBOTS_DISALLOW } from "../lib/seo";

export default function robots(): MetadataRoute.Robots {
  return {
    rules: { userAgent: "*", allow: ROBOTS_ALLOW, disallow: ROBOTS_DISALLOW },
    sitemap: `${ORIGIN}/sitemap.xml`,
    host: ORIGIN,
  };
}
