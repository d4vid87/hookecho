import { getCollection } from "astro:content";
import { archiveLink } from "../data/archive-link.mjs";
import catalog from "../data/radar-education.json";
import { mooreReplay } from "../data/moore-replay.mjs";

export async function GET() {
  const storms = await getCollection("storms");
  const bySlug = new Map(storms.map(storm => [storm.id, storm.data]));
  const records = catalog.cases.map(({slug}) => {
    const storm = bySlug.get(slug);
    if (!storm) throw new Error(`Missing radar education archive: ${slug}`);
    const date = storm.date.toLocaleDateString("en-US", {
      year: "numeric", month: "long", day: "numeric", timeZone: "UTC",
    });
    const watch = slug === mooreReplay.slug ? mooreReplay.path : `/storms/${slug}/`;
    return [slug, {date, station: storm.site, link: archiveLink(storm), media: `/education/${slug}.jpg`, watch}];
  });
  return Response.json(Object.fromEntries(records));
}
