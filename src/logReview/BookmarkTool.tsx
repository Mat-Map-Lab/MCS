import { IconBookmark, ToolButton } from "../panels/map/MapControls";

/** The Log Map's Bookmark tool (2D and 3D): while it is down, a click on a track or a message dot
 *  bookmarks its moment. */
export function BookmarkTool({ active, onClick }: { active: boolean; onClick: () => void }) {
  return (
    <ToolButton
      icon={<IconBookmark />}
      label="Bookmark"
      title="Bookmark: click a track or a message dot to bookmark its moment (where the track passes more than once, pick the pass). Click again to put the tool down."
      active={active}
      onClick={onClick}
    />
  );
}
