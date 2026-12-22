import { ReactNode } from "react";

/**
 * A sidebar icon with a count on its corner, shown only while the sidebar
 * is folded (unfolded, the count sits at the end of the row). It hangs over
 * the icon's corner so the folded width stays the same.
 */
export function RailIcon({ icon, count }: { icon: ReactNode; count?: number }) {
  return (
    <span className="rail-icon">
      {icon}
      {!!count && <span className="rail-count">{count > 99 ? "99+" : count}</span>}
    </span>
  );
}
