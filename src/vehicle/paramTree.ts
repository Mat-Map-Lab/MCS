// Group parameter names into a prefix tree, like Mission Planner's Full Parameter Tree: a branch
// exists where at least two parameters share a prefix ending in "_" (SERVO_ → SERVO1_ …). The
// tree holds only these groups; the grid next to it lists the parameters of the chosen group.
import { t } from "@lingui/core/macro";
import { naturalCompare } from "./paramStore";

export interface TreeNode {
  /** Prefix including the trailing "_" ("" for All). */
  prefix: string;
  /** Shown text: the prefix without its trailing "_". */
  label: string;
  /** Parameters under this node (all depths). */
  count: number;
  children: TreeNode[];
}

/** Next segment of `name` after `prefix`, including its "_" ("" if it is the last segment). */
function nextSegment(name: string, prefix: string): string {
  const i = name.indexOf("_", prefix.length);
  return i < 0 ? "" : name.slice(prefix.length, i + 1);
}

function build(names: string[], prefix: string): TreeNode[] {
  const groups = new Map<string, string[]>();
  for (const n of names) {
    const seg = nextSegment(n, prefix);
    if (!seg) continue; // a parameter directly at this level, not a group
    const key = prefix + seg;
    const g = groups.get(key);
    if (g) g.push(n);
    else groups.set(key, [n]);
  }
  const nodes: TreeNode[] = [];
  for (const [p, members] of groups) {
    if (members.length < 2) continue;
    nodes.push({ prefix: p, label: p.slice(0, -1), count: members.length, children: build(members, p) });
  }
  return nodes.sort((a, b) => naturalCompare(a.prefix, b.prefix));
}

export function buildTree(names: string[]): TreeNode {
  return { prefix: "", label: t({ message: "All", context: "all parameters" }), count: names.length, children: build(names, "") };
}
