import type { Manifest } from "../../types/bindings";

/** The Kansha that wrote a backup and, for one made before an upgrade, the
 * version whose data it holds (BAK-035). */
export function madeBy(m: Pick<Manifest, "app_version" | "upgraded_from">): string {
  return m.upgraded_from ? `${m.app_version}, before the upgrade from ${m.upgraded_from}` : m.app_version;
}
