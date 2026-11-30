import rss from "@astrojs/rss";
import { getCollection } from "astro:content";
import { mooreReplay } from "../data/moore-replay.mjs";

export async function GET(context) {
  const posts = await getCollection("blog");
  const items = posts.map((post) => ({
    title: post.data.title,
    description: post.data.description,
    pubDate: post.data.date,
    link: `/blog/${post.id}/`,
  }));
  items.push({
    title: mooreReplay.title,
    description: mooreReplay.description,
    pubDate: new Date(mooreReplay.watchPublished),
    link: new URL(`${mooreReplay.path}?from=rss`, context.site).href,
  });
  return rss({
    title: "HookEcho",
    description: "Release notes, historical radar replays, and plain-language weather radar lessons.",
    site: context.site,
    items: items.sort((a, b) => b.pubDate.valueOf() - a.pubDate.valueOf() || a.link.localeCompare(b.link)),
  });
}
