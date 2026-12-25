# Example MCS plugins

One for each way a plugin can be seen:

- **Breadcrumbs**, a panel, the same plugin in two languages. It draws the vehicle's track on the MCS
  maps, puts a _Base_ marker you can drag, shows the distance from the vehicle to it, and sends RTL when
  you click its button (MCS asks you first). A run lists the mission's legs.
- **Browser page:** the altitude and an RTL button on a page in your browser.
- **Own window:** the altitude in a window made with tkinter.

| Folder               | Needs                          | Helper to copy into your plugin         |
| -------------------- | ------------------------------ | --------------------------------------- |
| `node/breadcrumbs`   | Node 18+ on PATH               | `mcs-plugin.mjs`                        |
| `node/browser-page`  | Node 18+ on PATH               | `mcs-plugin.mjs`                        |
| `python/breadcrumbs` | Python 3.8+ on PATH (`python`) | `mcs_plugin.py` (standard library only) |
| `python/own-window`  | the same, with tkinter         | `mcs_plugin.py`                         |

To try one, in MCS open **SETTINGS > Plugins**, click **Add plugin folder…**, pick the folder and tick
its permissions. Then add a **Plugin** panel to a screen and choose it there.

How plugins work, the manifest and every message: [docs/plugins.md](../../docs/plugins.md).

MCS's tests run Breadcrumbs (`crates/mcs-plugin/tests/examples.rs`), skipped when its interpreter isn't
installed, and read the others' manifests.
