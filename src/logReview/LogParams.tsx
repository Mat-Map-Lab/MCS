// LOG REVIEW parameters: the parameters the log recorded (PARM), grouped by prefix like the Full
// Parameter Tree (paramTree.ts), with the firmware's documentation when there is some. Read
// only: these are the vehicle's values when it flew, not the vehicle's now.
import { t } from "@lingui/core/macro";
import { Trans } from "@lingui/react/macro";
import { useMemo, useState } from "react";
import { useStore } from "../core/store";
import type { ReviewParam } from "../core/types";
import { buildTree, type TreeNode } from "../vehicle/paramTree";
import { naturalCompare } from "../vehicle/paramStore";
import { docStore, docsStore, fmtValue } from "./reviewStore";

/** A value with its documented meaning ("1 (Enabled)"). */
function described(v: number, values: Array<[number, string]> | undefined): string {
  const label = values?.find(([n]) => n === v)?.[1];
  return label ? `${fmtValue(v)} (${label})` : fmtValue(v);
}

export function LogParams() {
  const { summary } = useStore(docStore);
  const docs = useStore(docsStore);
  const [prefix, setPrefix] = useState("");
  const [filter, setFilter] = useState("");
  const [changedOnly, setChangedOnly] = useState(false);
  const params = summary?.params ?? [];
  const tree = useMemo(() => buildTree(params.map((p) => p.name)), [params]);
  const q = filter.trim().toUpperCase();
  const rows = useMemo(
    () =>
      params
        .filter((p) => p.name.startsWith(prefix) && (!q || p.name.includes(q)))
        .filter((p) => !changedOnly || p.first !== null || (p.default !== null && p.default !== p.value))
        .sort((a, b) => naturalCompare(a.name, b.name)),
    [params, prefix, q, changedOnly],
  );
  if (!summary) return null;
  if (!params.length)
    return (
      <div className="panel-empty">
        <Trans>This log recorded no parameters.</Trans>
      </div>
    );
  const shownCount = rows.length;
  const totalCount = params.length;
  return (
    <div className="log-params">
      <nav className="log-params-tree" aria-label={t`Parameter groups`}>
        <TreeRow node={tree} depth={0} selected={prefix} onSelect={setPrefix} />
      </nav>
      <div className="log-params-main">
        <div className="log-params-bar">
          <input
            type="search"
            placeholder={t({ message: "Filter", context: "placeholder: filter parameters by name" })}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            aria-label={t`Filter parameters`}
          />
          <label>
            <input type="checkbox" checked={changedOnly} onChange={(e) => setChangedOnly(e.target.checked)} /> <Trans>Not default or changed in flight</Trans>
          </label>
          <span className="log-params-count">
            <Trans>
              {shownCount} of {totalCount}
            </Trans>
          </span>
        </div>
        <div className="log-params-scroll">
          <table className="log-params-table">
            <thead>
              <tr>
                <th>
                  <Trans context="table column: parameter name">Name</Trans>
                </th>
                <th>
                  <Trans context="table column">Value</Trans>
                </th>
                <th>
                  <Trans context="table column: default value">Default</Trans>
                </th>
                <th>
                  <Trans context="table column">Units</Trans>
                </th>
                <th>
                  <Trans context="table column">Description</Trans>
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((p) => (
                <ParamRow key={p.name} p={p} meta={docs?.params[p.name]} />
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}

function ParamRow({
  p,
  meta,
}: {
  p: ReviewParam;
  meta: { displayName: string; description: string; units: string; values: Array<[number, string]> } | undefined;
}) {
  const notDefault = p.default !== null && p.default !== p.value;
  const first = p.first === null ? null : fmtValue(p.first);
  return (
    <tr className={notDefault ? "not-default" : undefined}>
      <td className="log-param-name" title={meta?.displayName}>
        {p.name}
      </td>
      <td>
        {described(p.value, meta?.values)}
        {first !== null && (
          <span className="log-param-changed" title={t`Changed during the log`}>
            {" "}
            <Trans>(was {first})</Trans>
          </span>
        )}
      </td>
      <td>{p.default === null ? "" : fmtValue(p.default)}</td>
      <td>{meta?.units ?? ""}</td>
      <td className="log-param-desc">{meta?.description ?? ""}</td>
    </tr>
  );
}

function TreeRow({ node, depth, selected, onSelect }: { node: TreeNode; depth: number; selected: string; onSelect: (p: string) => void }) {
  const [open, setOpen] = useState(depth === 0);
  return (
    <>
      <button
        className={`log-tree-row ${selected === node.prefix ? "active" : ""}`}
        style={{ paddingInlineStart: 6 + depth * 12 }}
        onClick={() => onSelect(node.prefix)}
      >
        <span
          className="log-caret"
          onClick={(e) => {
            e.stopPropagation();
            setOpen(!open);
          }}
        >
          {node.children.length ? (open ? "▾" : "▸") : ""}
        </span>
        {node.label} <span className="log-tree-count">{node.count}</span>
      </button>
      {open && node.children.map((c) => <TreeRow key={c.prefix} node={c} depth={depth + 1} selected={selected} onSelect={onSelect} />)}
    </>
  );
}
