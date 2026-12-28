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

**No connection** means MCS may go online but its requests are failing. While MCS
is **Offline**, or a [policy](#set-by-an-administrator) sets the network, links to web pages aren't opened. Their address
is copied instead, so you can open it elsewhere.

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

MCS uses the proxy in the `ALL_PROXY`, `HTTPS_PROXY` or `HTTP_PROXY` environment variable. If none is set, it
uses the one set in Windows. The page shows which.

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
4. Fill in the **Attribution** the provider asks for, and its highest zoom level in **Max level**.
5. Press **Add server**.

It is then a source on every map, under the kind you chose. Its tiles are kept for offline use like the
others. Two kinds are overlays instead: **Overlay (static)**, and **Overlay (loop)** for time-stamped
frames such as radar. Loop frames are never kept. See [Maps and layers](/guide/maps).

## The map and terrain folder

**SETTINGS › General › Map and terrain data** shows where map tiles and terrain are kept.

![The Map and terrain data settings: the default or a custom folder, what is in it, and the source of terrain heights](./images/online-offline/data-folder.webp)

- **Default folder** is the one chosen when MCS was installed. Otherwise it is Mission Planner's folder
  if there is one, else `C:\ProgramData\MCS`. On Linux it is `~/.local/share/MCS/data`. In Mission Planner's folder, every area you have already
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
6. Turn on **Offline coverage** in Layers and look over the site again. Dark blue is full detail, and the terrain
   there should be inside the pink line. See [Check what is on this PC](/guide/maps#check-what-is-on-this-pc).
7. In **SETTINGS › Online services › Parameter dictionaries**, download the firmware releases your
   vehicles run. Without them, parameters have no descriptions offline.
8. To simulate in the field, start each vehicle once on [SIMULATE](/guide/simulator). The installer includes the
   stable Plane, QuadPlane, Copter, Rover and Boat simulators. Heli, Beta and Latest are downloaded
   on their first start.
9. Set MCS to **Offline** and go over the site, the mission and the parameters again. What is missing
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

MCS reads the policy once, when it starts. After a change, restart MCS and look at **SETTINGS › Online
services**: the settings you locked must show 🔒.

### In the registry

The policy is under `HKEY_LOCAL_MACHINE\Software\MCS`, not under `Software\Policies`:

| Name                      | Type   | Value                                                                   |
| ------------------------- | ------ | ----------------------------------------------------------------------- |
| `Network`                 | String | `Off`, `MirrorsOnly` or `Online`: what a new install starts with        |
| `NetworkLocked`           | DWORD  | `1`: users can't change `Network`. Does nothing without it              |
| `MirrorHosts`             | String | The only hosts MCS may use for addresses of your own, separated by `;`  |
| `Proxy`                   | String | Used instead of Windows' proxy, such as `http://proxy.example.org:8080` |
| `CommercialTileDownloads` | DWORD  | `0`: Google Maps and Bing Maps are locked off                           |

`MirrorHosts` covers mirrors, those in the policy too, and users' tile servers, NTRIP casters and video streams.

With `Proxy` set, NTRIP casters, RTSP cameras and WebRTC streams can't connect: their streams can't go through a proxy.

Three subkeys hold one string value per service or group. The value's name is an id from the
[tables below](#group-and-service-ids):

- `Groups`: `On`, `Ask` or `Off`, locked. For example `google` = `Off`.
- `GroupDefaults`: the same, but users may change it.
- `Mirrors`: a mirror's address, locked. For example `srtmTerrain` = `https://mirror.example.org/terrain`.

### With Group Policy

MCS has no ADMX template. Deploy the values as registry preference items:

1. In the **Group Policy Management Console**, edit the Group Policy Object for the PCs that run MCS.
2. Open **Computer Configuration › Preferences › Windows Settings › Registry**.
3. Right-click **Registry** and pick **New › Registry Item**.
4. Pick the action **Update** and the hive `HKEY_LOCAL_MACHINE`. As the key path, type `Software\MCS`, or a
   subkey such as `Software\MCS\Groups`.
5. Fill in the value's name, type and data from the tables here. **String** is `REG_SZ`, **DWORD** is `REG_DWORD`.
6. Repeat for each value. On one PC, restart MCS and check that 🔒 shows.

Microsoft describes the steps and the actions in
[Working with Windows Settings Preference Items](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2012-r2-and-2012/dn789188(v=ws.11)#registry-extension).

### In a file

The file `mcs-policy.json` in the same folder as the MCS program does the same job, installed or portable, and on
Linux too (`/usr/lib/MCS/mcs-policy.json`). The portable version comes with one that makes it start
**Offline**: edit that one.

```json
{
  "network": { "value": "mirrorsOnly", "locked": true },
  "mirrorHosts": ["mirror.example.org"],
  "proxy": "http://proxy.example.org:8080",
  "groups": {
    "google": { "value": "off", "locked": true },
    "video": { "value": "ask", "locked": false }
  },
  "mirrors": { "srtmTerrain": "https://mirror.example.org/terrain" }
}
```

A group with `"locked": false` is a default that users may change. Always write `locked`. Capital letters
count in the file, so copy the ids and values exactly. In the registry they don't.

Where both the file and the registry set something, the registry wins.

### Mistakes in a policy

::: warning A mistake in the registry can lock nothing
An unknown group or service id, an unknown group value or a mirror address that isn't `http://` or
`https://` is ignored. Only [MCS's log](/guide/troubleshooting#mcs-s-own-log) mentions it. Check for 🔒 after each change.
:::

These lock MCS **Offline** instead:

- a `Network` value that isn't one of the three;
- a registry value that can't be read, for example because it has the wrong type;
- a file that can't be read, or that has an unknown id or value in it.

While a policy locks MCS **Offline**, cameras on the local network don't play either, except UDP streams.

### Install it on many PCs

The Windows installer can run without questions, for example from a deployment tool. Run it as administrator:

```bat
MCS_<version>_x64-setup.exe /S /AllUsers
```

::: warning It closes MCS without asking
A silent install or uninstall closes MCS if it is running, and a vehicle in the air loses its ground station. Do it
when nobody is flying.
:::

| Option         | What it does                                                                                       |
| -------------- | -------------------------------------------------------------------------------------------------- |
| `/S`           | Silent: no windows, no questions                                                                   |
| `/AllUsers`    | Installs for every user of the PC, into `C:\Program Files\MCS`                                     |
| `/CurrentUser` | Instead: only for the user who runs it, into `%LOCALAPPDATA%\Programs\MCS`. Needs no administrator |
| `/NS`          | Makes no shortcuts                                                                                 |
| `/D=<folder>`  | Installs into another folder. It must come last, without quotes, even if it has spaces             |

An MCS that is already installed for the same users is updated where it is.

To choose the [map and terrain folder](#the-map-and-terrain-folder) for everyone, set the **String** value
`DataFolder` under `HKEY_LOCAL_MACHINE\Software\MCS` before you install. The installer keeps it. Without it, a silent
install picks the default folder.

To uninstall, run `uninstall.exe /S` from the program's folder, as administrator. Add `/DELETEAPPDATA` to also delete
the settings and layouts of the user who runs it. Other users' settings stay.

### Group and service ids

Groups, for `Groups`, `GroupDefaults` and `"groups"`:

| Group id             | In **SETTINGS › Online services**                    |
| -------------------- | ---------------------------------------------------- |
| `openStreetMap`      | **OpenStreetMap**                                    |
| `eox`                | **EOX imagery**                                      |
| `usgs`               | **USGS maps**                                        |
| `google`             | **Google Maps**                                      |
| `bing`               | **Bing Maps**                                        |
| `userServers`        | **Your tile servers**                                |
| `faa`                | **FAA sectional chart**                              |
| `iem`                | **IEM weather radar**                                |
| `noaa`               | **NOAA weather radar**                               |
| `arduPilotTerrain`   | **ArduPilot terrain (SRTM)**                         |
| `awsTerrain`         | **Terrain Tiles (AWS Open Data)**                    |
| `arduPilotDownloads` | **ArduPilot downloads (docs, simulators, firmware)** |
| `cubePilot`          | **CubePilot firmware**                               |
| `ntrip`              | **NTRIP casters (RTK corrections)**                  |
| `video`              | **Video streams**                                    |

Services, for `Mirrors` and `"mirrors"`:

| Service id          | Group                | What it is                                            |
| ------------------- | -------------------- | ----------------------------------------------------- |
| `openStreetMap`     | `openStreetMap`      | **OpenStreetMap**                                     |
| `eoxImagery`        | `eox`                | **EOX Sentinel-2 cloudless**                          |
| `usgsMaps`          | `usgs`               | **USGS The National Map**                             |
| `googleMaps`        | `google`             | **Google Maps**                                       |
| `bingMaps`          | `bing`               | **Bing Maps**                                         |
| `faaChart`          | `faa`                | **FAA VFR sectional chart**                           |
| `iemRadar`          | `iem`                | **IEM weather radar**                                 |
| `noaaRadar`         | `noaa`               | **NOAA weather radar**                                |
| `srtmTerrain`       | `arduPilotTerrain`   | **SRTM terrain (ArduPilot)**                          |
| `terrainTiles`      | `awsTerrain`         | **Terrain Tiles (AWS Open Data)**                     |
| `paramDocs`         | `arduPilotDownloads` | **ArduPilot parameter docs**                          |
| `sitl`              | `arduPilotDownloads` | **ArduPilot simulator downloads**                     |
| `arduPilotFirmware` | `arduPilotDownloads` | **ArduPilot firmware (flight controllers, DroneCAN)** |
| `cubePilotFirmware` | `cubePilot`          | **CubePilot firmware (DroneCAN)**                     |

Tile servers, NTRIP casters and video streams have no mirror: users type those addresses themselves.
