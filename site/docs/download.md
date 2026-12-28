---
outline: [2, 2]
---

# Download MCS

::: warning Experimental software
MCS is not certified or approved for any use and comes with no warranty. Test every change in
the simulator first, and keep a way to take control that doesn't depend on MCS.
[Read the safety notes](/guide/safety).
:::

<Downloads />

New to MCS? [Getting started](/guide/getting-started) takes you from here to a connected vehicle. For the `.deb` and
`.rpm` files, see [On Linux](/guide/getting-started#on-linux).

## Checking your download

Every file is served by GitHub Releases; this site hosts none.

**That the file is the one GitHub published:** compare its SHA-256 with the one above (click it
to copy):

```powershell
Get-FileHash .\MCS_<version>_x64-setup.exe -Algorithm SHA256
```

On Linux, in a terminal, from the folder you saved it to (`cd ~/Downloads`):

```sh
sha256sum MCS_<version>_amd64.deb
```

**That it was built by this repository's GitHub Actions**, from a commit you can look up: check
its build attestation with the [GitHub CLI](https://cli.github.com/). It prints the commit and
the workflow that built the file, and fails if the file was changed or built anywhere else.

```powershell
gh attestation verify .\MCS_<version>_x64-setup.exe --repo Mat-Map-Lab/MCS
```

On Linux:

```sh
gh attestation verify MCS_<version>_amd64.deb --repo Mat-Map-Lab/MCS
```

In each command, put the name of the file you downloaded.

Releases up to 0.1.1 have no attestation: check their SHA-256 only. On a PC with no internet
connection, download the attestation elsewhere first
(`gh attestation download <file> --repo Mat-Map-Lab/MCS`) and pass it with `--bundle`.

::: info Windows SmartScreen
The installer isn't code-signed yet, so Windows may show "Windows protected your PC". Check the
file as above first, then choose **More info** → **Run anyway**.
:::

::: info macOS
There are no new macOS versions for now: building them is paused.
:::

## Update or remove MCS

MCS doesn't tell you about new versions. Compare the version in **⚙ › About MCS…** with the one on this page.

### Update

Do it on the ground, with time to check the setup before you fly.

1. [Back up your setup](/guide/settings#make-a-full-backup). An older MCS may not read what a newer one saved, so the
   backup is your way back.
2. Disconnect from the vehicle and close MCS.
3. Install the new version:
   - **Installer:** run the new one. It replaces the old version and keeps your settings, missions, logs and maps.
   - **Portable:** unzip the new version into a new folder. Your settings aren't in the program's folder, so they carry
     over. If you edited `mcs-policy.json`, copy it to the new folder.
   - **Linux:** install the new package [the same way](/guide/getting-started#on-linux) as the first.

The first start after version 0.10 or older brings your screens and settings over, on Windows only.

### Remove

On Windows, uninstall **MCS** in **Settings › Apps**. **Delete the application data** also removes your settings,
screen layouts and RTK settings. It leaves these:

- the map and terrain folder, because Mission Planner may use it too
- your telemetry logs
- the mission you were editing, logic functions, plugins and downloaded simulators, in `%LOCALAPPDATA%\MCS`

For the portable version, delete its folder. Your settings stay in `%LOCALAPPDATA%\MCS`: on a borrowed PC, delete that
folder too.

On Linux, use `sudo apt remove mcs` or `sudo dnf remove mcs`. Your settings stay in `~/.local/share/MCS`.
