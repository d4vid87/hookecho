const form = document.querySelector("#report");
const status = document.querySelector("#status");
form.addEventListener("submit", async event => {
  event.preventDefault();
  const fields = Object.fromEntries(new FormData(form));
  const file = fields.file;
  delete fields.file;
  fields.lat = Number(fields.lat);
  fields.lon = Number(fields.lon);
  fields.consent = fields.consent === "on";
  fields.occurred += ":00Z";
  const metadata = btoa(String.fromCharCode(...new TextEncoder().encode(JSON.stringify(fields))));
  event.submitter.disabled = true;
  status.textContent = "Sending report…";
  try {
    const response = await fetch("/api/submit", {
      method: "POST", headers: {"Content-Type": file.type, "X-HookEcho-Report": metadata}, body: file,
    });
    const result = await response.json();
    if (!response.ok) throw new Error(result.error);
    form.reset();
    status.textContent = `Received report ${result.id}. It is awaiting review.`;
  } catch (error) {
    status.textContent = error.message || "The report could not be sent.";
  } finally {
    event.submitter.disabled = false;
  }
});
