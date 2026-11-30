import { mooreReplay as replay } from "../data/moore-replay.mjs";

const xml = (value) => String(value).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

export function GET({ site }) {
  return new Response(`<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:video="http://www.google.com/schemas/sitemap-video/1.1">
  <url>
    <loc>${xml(new URL(replay.path, site))}</loc>
    <video:video>
      <video:thumbnail_loc>${xml(new URL(replay.poster, site))}</video:thumbnail_loc>
      <video:title>${xml(replay.title)}</video:title>
      <video:description>${xml(replay.description)}</video:description>
      <video:content_loc>${xml(new URL(replay.video, site))}</video:content_loc>
      <video:duration>${Math.ceil(replay.duration)}</video:duration>
      <video:publication_date>${replay.uploadDate}</video:publication_date>
    </video:video>
  </url>
</urlset>
`, { headers: { "content-type": "application/xml; charset=utf-8" } });
}
