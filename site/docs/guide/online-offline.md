---
description: Choose what MCS may download, use your own mirrors and tile servers, and prepare a laptop to fly without internet.
---

# Online, offline and map data

MCS flies without internet. This page covers what it downloads when it may, how to stop it, and how to
get a laptop ready for a field with no connection.

## Online, Mirrors only, Offline

Click the network status at the top right.

![The network menu: Online, Mirrors only and Offline, and a link to Online services](./images/online-offline/menu.webp)

| Choice           | What MCS may reach                                                        |
| ---------------- | ------------------------------------------------------------------------- |
| **Online**       | The outside services, each by its own setting                             |
| **Mirrors only** | Only the mirrors and tile servers you or your organization set            |
| **Offline**      | Nothing outside this PC. Maps and terrain come from what is already on it |

Links to vehicles (serial, UDP, TCP and the GCS relay) work the same in all three. An
[NTRIP caster](/guide/connections#from-an-ntrip-caster) isn't a vehicle link: it is
refused while MCS is **Offline**. A camera on your own network
[plays in the Video panel](/guide/video#offline) in all three.

**No connection** means MCS may go online but its requests are failing. While MCS is offline, links to web pages
aren't opened: their address is copied instead.

The installed version starts **Online**. The portable version starts **Offline**.

## Each service's setting

**SETTINGS › Online services** lists every outside service MCS can use, with its address and how many
requests were sent since MCS started.

![The Online services page: the network choice, then each service with its setting and Mirror button](./images/online-offline/services.webp)

- **On**: downloads when needed.
- **Ask first**: asks the first time it is needed. **Allow** turns it On. **Just this once** lasts until
  MCS closes. **Not now** isn't asked again until MCS closes.
- **Off**: never.

The **location** tag marks services whose requests show the provider where your map or vehicle is.
The **large** tag marks big downloads: these ask first on a connection Windows treats as metered, such as a
phone's hotspot.

Everything is **On** at first except Google Maps and Bing Maps. Their terms don't allow other
programs to download their tiles, so read the notice before you turn them on.

MCS uses the proxy set in Windows, or the one in `HTTPS_PROXY`. The page shows which.

## Mirrors

A mirror is your own copy of a service, for example on your organization's network. Press **Mirror…**
beside a service, type its base address and press **Save**.

![The ArduPilot terrain service with a mirror address typed in](./images/online-offline/mirror.webp)

Requests then go to the mirror, with the same paths as on the original server, both **Online** and in
**Mirrors only**. Empty the box and save to go back to the original.

## Your own tile servers

You can add map imagery from any tile server you are allowed to use.

![The form for adding a tile server: name, kind, address, attribution and highest level](./images/online-offline/tile-server.webp)

1. In **SETTINGS › Online services**, under **Your tile servers**, press **Add a tile server…**
2. Give it a name, and the **Kind** of map it is.
3. Type the address with `{z}`, `{x}` and `{y}` where the tile's numbers go. **What the address may
   hold** lists the other forms.
4. Fill in the **Attribution** the provider asks for, and the highest level it has.
5. Press **Add server**.

It is then a source on every map, under the kind you chose. Its tiles are kept for offline use like the
others. Two kinds are overlays instead: **Overlay (static)**, and **Overlay (loop)** for time-stamped
frames such as radar. Loop frames are never kept. See [Maps and layers](/guide/maps).

## The map and terrain folder

**SETTINGS › General › Map and terrain data** shows where map tiles and terrain are kept.

![The Map and terrain data settings: the default or a custom folder, what is in it, and the source of terrain heights](./images/online-offline/data-folder.webp)

- **Default folder** is the one chosen when MCS was installed. Otherwise it is Mission Planner's folder
  if there is one, else `C:\ProgramData\MCS`. In Mission Planner's folder, every area you have already
  viewed there works in MCS too.
- **Custom folder** can be anywhere, such as an external drive. Pick the folder that _contains_
  `gmapcache` and `srtm`, not one of those two.

The lines below say which maps and how many terrain tiles were found. MCS comes with no map or terrain data.

**Terrain heights** picks where ground heights come from:

| Source                  | What it is                                                                         |
| ----------------------- | ---------------------------------------------------------------------------------- |
| **SRTM (ArduPilot)**    | The default, as in Mission Planner. A radar surface: buildings and trees are in it |
| **Terrain Tiles (AWS)** | A mix of sources, with bare ground and more detail in some places such as the US   |

If the chosen source has gaps, you can let the other fill them for each use, such as the maps or the
mission checks.

::: warning Terrain data isn't a survey
It can be wrong by many meters, and it doesn't show new buildings, masts or wires. Leave a margin and
look at the site.
:::

## Prepare a laptop for the field

MCS keeps the map tiles and terrain it downloads. There is no "download this area" button: you look at
the area while online, and it is there offline.

1. Set MCS to **Online**.
2. On the map you will fly with, go to the site. Look over the whole area at each zoom level you will
   use, down to the closest. Wait for the map to fill in before you move on.
3. Do the same for each other map type or source you want.
4. Hold the mouse over the site, zoomed in to level 9 or more, until **Ground** shows a height. SRTM comes in
   squares of 1° by 1°: if the site is near an edge, do it on both sides.
5. If you use the 3D view, open it there too.
6. In **SETTINGS › Online services › Parameter dictionaries**, download the firmware releases your
   vehicles run. Without them, parameters have no descriptions offline.
7. To simulate in the field, start each vehicle once on [SIMULATE](/guide/simulator). The installer includes the
   stable Plane, QuadPlane, Copter, Rover and Boat simulators. Heli, Beta and Latest are downloaded
   on their first start.
8. Set MCS to **Offline** and go over the site, the mission and the parameters again. What is missing
   now will be missing in the field.

![The Parameter dictionaries table: the releases on this PC, others to download, and Export and Import](./images/online-offline/dictionaries.webp)

Weather radar is never kept, so it isn't there offline. FAA charts are, but they expire: the map
warns you when the chart is out of date.

### A laptop that never goes online

Prepare another PC as above, then carry the data over:

- Copy its map and terrain folder, and pick the copy as the **Custom folder**.
- Use **Export…** under **Parameter dictionaries**, and **Import…** on the laptop.

Check that the map providers' terms allow the copy.

## Set by an administrator

An administrator can set or lock all of this for a PC. Locked settings show 🔒, and the page names
where the policy comes from.

The policy is in the registry under `HKEY_LOCAL_MACHINE\Software\MCS`:

| Name                      | Type   | Value                                                                   |
| ------------------------- | ------ | ----------------------------------------------------------------------- |
| `Network`                 | String | `Off`, `MirrorsOnly` or `Online`: what a new install starts with        |
| `NetworkLocked`           | DWORD  | `1`: users can't change it                                              |
| `MirrorHosts`             | String | The only hosts that mirrors and tile servers may use, separated by `;`  |
| `Proxy`                   | String | Used instead of Windows' proxy, such as `http://proxy.example.org:8080` |
| `CommercialTileDownloads` | DWORD  | `0`: Google Maps and Bing Maps are locked off                           |

Three subkeys hold one string value per service or group:

- `Groups`: `On`, `Ask` or `Off`, locked. For example `google` = `Off`.
- `GroupDefaults`: the same, but users may change it.
- `Mirrors`: a mirror's address, locked. For example `srtmTerrain` = `https://mirror.example.org/terrain`.

For the portable version, the file `mcs-policy.json` beside `mcs.exe` does the same job:

```json
{
  "network": { "value": "mirrorsOnly", "locked": true },
  "mirrorHosts": ["mirror.example.org"],
  "groups": { "google": { "value": "off", "locked": true } },
  "mirrors": { "srtmTerrain": "https://mirror.example.org/terrain" }
}
```

Where both set something, the registry wins. A policy that can't be read locks MCS **Offline**.
