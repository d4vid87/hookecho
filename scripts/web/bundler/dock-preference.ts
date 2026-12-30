export const defaultDesktopLayout = "station";

// Remember which view to launch separately from the last dock visited.
// Full map should opt out without losing the saved template or its edits.
const key = (profile: string) => "hookecho-use-template-v1:" + profile;
export function opensTemplate(profile: string) {
  try {
    return localStorage.getItem(key(profile)) === "1";
  } catch {
    return false;
  }
}

export function rememberTemplate(profile: string, enabled: boolean) {
  try {
    if (enabled) localStorage.setItem(key(profile), "1");
    else localStorage.removeItem(key(profile));
    return true;
  } catch {
    return false;
  }
}
