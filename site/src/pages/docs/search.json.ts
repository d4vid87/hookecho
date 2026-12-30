import { getCollection, render } from "astro:content";

export async function GET() {
  const pages = (await getCollection("docs")).sort(
    (a, b) => a.data.order - b.data.order,
  );
  const entries = await Promise.all(
    pages.map(async (page) => {
      const { headings } = await render(page);
      const chapters = page.body!.split(/^## .+$/gm);
      return headings
        .filter((h) => h.depth === 2)
        .map((h, i) => ({
          url: "/docs/" + page.id + "/#" + h.slug,
          title: page.data.title,
          chapter: h.text,
          text: chapters[i + 1]
            .replace(/\]\(.*?\)|[*`#]/g, "")
            .replace(/\s+/g, " "),
        }));
    }),
  );
  return Response.json(entries.flat());
}
