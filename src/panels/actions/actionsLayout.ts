// Layout of the Actions tab: which sections there are, their order and which are hidden. Used by
// the tab itself (▲ ▼ on each section) and by LAYOUT > Actions tab. Settings: `actions.order`,
// `actions.hidden`.
import { useSetting } from "../../core/settings";

export type SectionId = "arming" | "mission" | "modes" | "targets";

export const SECTION_TITLES: Record<SectionId, string> = {
  arming: "Arming",
  mission: "Mission",
  modes: "Flight mode",
  targets: "Speed, altitude & loiter radius",
};

export const SECTION_HINTS: Record<SectionId, string> = {
  arming: "Arm / Disarm, Force, the armed indicator and the safety switch",
  mission: "Go to a mission item, previous / next",
  modes: "Mode list and quick mode buttons (RTL among them)",
  targets: "Change speed, change altitude, loiter radius",
};

export const DEFAULT_ORDER: SectionId[] = ["arming", "mission", "modes", "targets"];

const isSection = (s: string): s is SectionId => (DEFAULT_ORDER as string[]).includes(s);

export interface ActionsLayout {
  /** Every section, in the user's order (new sections at the end, unknown ones dropped). */
  order: SectionId[];
  hidden: Set<SectionId>;
  /** Move a section up / down among `among` (all sections, or only the visible ones). */
  move: (id: SectionId, by: -1 | 1, among?: SectionId[]) => void;
  setHidden: (id: SectionId, hidden: boolean) => void;
  reset: () => void;
}

export function useActionsLayout(): ActionsLayout {
  const [saved, setSaved] = useSetting<string[]>("actions.order", DEFAULT_ORDER);
  const [hiddenList, setHiddenList] = useSetting<string[]>("actions.hidden", []);
  const order = [...new Set([...saved.filter(isSection), ...DEFAULT_ORDER])];
  const hidden = new Set(hiddenList.filter(isSection));
  return {
    order,
    hidden,
    move: (id, by, among = order) => {
      const i = among.indexOf(id);
      const other = among[i + by];
      if (i < 0 || !other) return;
      // Swap the two in the full order (hidden sections in between keep their place).
      const list = [...order];
      const a = list.indexOf(id);
      const b = list.indexOf(other);
      [list[a], list[b]] = [list[b], list[a]];
      setSaved(list);
    },
    setHidden: (id, h) => setHiddenList(h ? [...hidden, id] : [...hidden].filter((x) => x !== id)),
    reset: () => {
      setSaved(DEFAULT_ORDER);
      setHiddenList([]);
    },
  };
}
