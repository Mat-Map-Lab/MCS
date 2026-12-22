# Example MCS plugins

Breadcrumbs, the same plugin in two languages. It:

- draws the vehicle's track on the MCS maps;
- puts a _Base_ marker you can drag;
- shows the distance from the vehicle to the marker on its page;
- sends RTL when you click the page's button (MCS asks you first).

| Folder               | Needs                          | Helper to copy into your plugin         |
| -------------------- | ------------------------------ | --------------------------------------- |
| `node/breadcrumbs`   | Node 18+ on PATH               | `mcs-plugin.mjs`                        |
| `python/breadcrumbs` | Python 3.8+ on PATH (`python`) | `mcs_plugin.py` (standard library only) |

To try one, in MCS open **SYSTEM > Plugins**, click **Add plugin folder…**, pick the folder, tick
its permissions and click **Start**. **Run now** makes its page.

How plugins work, the manifest and every message: [docs/plugins.md](../../docs/plugins.md).

MCS's tests run both examples (`crates/mcs-plugin/tests/examples.rs`). Each one is
skipped when its interpreter isn't installed.
