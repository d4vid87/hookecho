const shelf = document.querySelector<HTMLDetailsElement>(".shelf")!;
const dialog = document.querySelector("dialog")!;
const search = dialog.querySelector("input")!;
const results = dialog.querySelector(".results")!;
type Entry = { url: string; title: string; chapter: string; text: string };
let index: Entry[] = [];
function match() {
  const terms = search.value.toLowerCase().trim().split(/\s+/);
  const matches = index.filter((item) => {
    const content = [item.title, item.chapter, item.text]
      .join(" ")
      .toLowerCase();
    return terms.every((term) => content.includes(term));
  });
  results.replaceChildren();
  for (const item of matches) {
    const a = document.createElement("a");
    a.href = item.url;
    a.textContent = item.title + " / " + item.chapter;
    a.onclick = () => dialog.close();
    results.append(a);
  }
  if (!matches.length)
    results.textContent =
      "No matching chapters. Try a product name or station code.";
}
async function openSearch() {
  shelf.open = false;
  dialog.showModal();
  search.select();
  if (!index.length) {
    results.textContent = "Loading guides…";
    try {
      const res = await fetch("/docs/search.json");
      if (!res.ok) throw new Error();
      index = await res.json();
    } catch {
      results.textContent =
        "Couldn’t load search. Use the Guides menu or try again.";
      return;
    }
  }
  match();
}
search.oninput = match;
dialog.querySelector("form")!.onsubmit = (e) => {
  if (!e.submitter) {
    e.preventDefault();
    results.querySelector("a")?.click();
  }
};
search.onkeydown = (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    results.querySelector("a")?.click();
  }
};
document.querySelector(".search")!.addEventListener("click", openSearch);
document.addEventListener("click", (e) => {
  if (!shelf.contains(e.target as Node)) shelf.open = false;
  if (e.target === dialog) dialog.close();
});
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && shelf.open) {
    shelf.open = false;
    shelf.querySelector("summary")!.focus();
  }
  if (dialog.open || e.target instanceof HTMLInputElement) return;
  if (e.key === "/" || ((e.metaKey || e.ctrlKey) && e.key === "k")) {
    e.preventDefault();
    openSearch();
  }
});

const rail = document.querySelector<HTMLElement>(".rail .wrap");
if (rail) {
  const chapters = Array.from(document.querySelectorAll("article section"));
  const links = rail.querySelectorAll("a");
  let active = -1;
  function track() {
    const end =
      window.innerHeight + window.scrollY >=
      document.documentElement.scrollHeight - 2;
    const i = end
      ? chapters.length - 1
      : Math.max(
          0,
          chapters.findLastIndex((c) => c.getBoundingClientRect().top <= 100),
        );
    if (active === i) return;
    if (active >= 0) links[active].removeAttribute("aria-current");
    active = i;
    const link = links[i];
    link.setAttribute("aria-current", "location");
    rail!.scrollLeft =
      link.offsetLeft - (rail!.clientWidth - link.offsetWidth) / 2;
  }
  addEventListener("scroll", track, { passive: true });
  track();
}

document
  .querySelectorAll<HTMLButtonElement>("[data-choice]")
  .forEach((button, i) => {
    button.onclick = () => {
      document
        .querySelectorAll("[data-choice]")
        .forEach((b) => b.setAttribute("aria-pressed", String(button === b)));
      document
        .querySelectorAll<HTMLElement>("[data-panel]")
        .forEach((p, j) => (p.hidden = i !== j));
    };
  });
document
  .querySelectorAll<HTMLButtonElement>("[data-group]")
  .forEach((button) => {
    button.onclick = () => {
      document
        .querySelectorAll("[data-group]")
        .forEach((b) => b.setAttribute("aria-pressed", String(button === b)));
      document
        .querySelectorAll<HTMLElement>("[data-topic]")
        .forEach(
          (a) =>
            (a.hidden =
              !!button.dataset.group &&
              a.dataset.topic !== button.dataset.group),
        );
    };
  });
document.querySelectorAll("pre").forEach((pre) => {
  const copy = document.createElement("button");
  copy.textContent = "Copy";
  copy.onclick = async () => {
    try {
      await navigator.clipboard.writeText(
        pre.querySelector("code")!.textContent!.trim(),
      );
      copy.textContent = "Copied";
    } catch {
      copy.textContent = "Select text to copy";
    }
    setTimeout(() => (copy.textContent = "Copy"), 2300);
  };
  pre.before(copy);
  copy.className = "copy";
});
