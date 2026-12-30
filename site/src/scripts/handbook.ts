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
