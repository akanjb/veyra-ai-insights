import { useCallback, useState, useSyncExternalStore } from "react";

/** From this window width on, the full sidebar leaves the page enough room (§2.2). */
const WIDE_QUERY = "(min-width: 1200px)";

function subscribe(listener: () => void): () => void {
  const query = matchMedia(WIDE_QUERY);
  query.addEventListener("change", listener);
  return () => {
    query.removeEventListener("change", listener);
  };
}

/**
 * Whether the sidebar is an icon rail. It follows the window width until the user toggles
 * it; from then on their choice stands.
 */
export function useSidebar(): { collapsed: boolean; toggleSidebar: () => void } {
  const wide = useSyncExternalStore(subscribe, () => matchMedia(WIDE_QUERY).matches);
  const [chosen, setChosen] = useState<boolean | null>(null);
  const collapsed = chosen ?? !wide;
  const toggleSidebar = useCallback(() => {
    setChosen(!collapsed);
  }, [collapsed]);
  return { collapsed, toggleSidebar };
}
