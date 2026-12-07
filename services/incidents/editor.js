const form = document.querySelector("#review");
const status = document.querySelector("#status");
const inbox = document.querySelector("#inbox");
let preview;

async function json(url, headers, body) {
  const response = await fetch(url, body ? {
    method: "POST", headers: {...headers, "Content-Type": "application/json"}, body: JSON.stringify(body),
  } : {headers});
  const result = await response.json();
  if (!response.ok) throw new Error(result.error);
  return result;
}

form.addEventListener("submit", async event => {
  event.preventDefault();
  const fields = Object.fromEntries(new FormData(form));
  const headers = {Authorization: `Bearer ${fields.token}`};
  const action = event.submitter.value;
  status.textContent = "Working…";
  event.submitter.disabled = true;
  try {
    if (action !== "list") {
      const update = action === "correct" ? JSON.parse(fields.update || "{}") : {};
      const result = await json("/api/review", headers, {
        ...(action === "program" ? {snapshot: JSON.parse(fields.program)} : {}),
        ...(action === "context" ? {title: fields.context_title, kind: fields.kind, link: fields.link,
          occurred: fields.occurred, known: fields.known, expires: fields.expires} : {}),
        ...update, action, verify_archive: fields.verify_archive === "on", context_id: Number(fields.context_id) || null, id: Number(fields.id), incident: fields.incident,
        relation: fields.relation, related: Number(fields.related) || null, reason: fields.reason,
      });
      status.replaceChildren(document.createTextNode(result.id ? `Saved report ${result.id}. `
        : result.revision ? `Published program revision ${result.revision}.` : "Incident timeline updated."));
      if (["publish", "correct", "withdraw"].includes(action)) {
        const link = document.createElement("a");
        link.href = `/report/${result.id}`;
        link.textContent = "Open public report";
        status.append(link);
      }
    } else {
      status.textContent = "Inbox loaded.";
    }
    if (preview) URL.revokeObjectURL(preview);
    inbox.replaceChildren();
    for (const report of await json("/api/inbox", headers)) {
      const entry = document.createElement("p");
      const select = document.createElement("button");
      select.type = "button";
      select.textContent = `Review ${report.id} · ${report.title} · ${report.place}`;
      select.onclick = async () => {
        form.elements.id.value = report.id;
        status.textContent = report.description;
        try {
          const response = await fetch(`/api/preview/${report.id}`, {headers});
          if (!response.ok) throw new Error("Preview unavailable.");
          entry.querySelector("img,video")?.remove();
          if (preview) URL.revokeObjectURL(preview);
          preview = URL.createObjectURL(await response.blob());
          const media = document.createElement(report.kind === "video/mp4" ? "video" : "img");
          media.controls = true;
          media.alt = report.description;
          media.src = preview;
          entry.append(media);
        } catch (error) {
          status.textContent = error.message;
        }
      };
      entry.append(select);
      inbox.append(entry);
    }
  } catch (error) {
    status.textContent = error.message;
  } finally {
    event.submitter.disabled = false;
  }
});
