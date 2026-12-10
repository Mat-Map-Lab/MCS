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

## Checking your download

Every file is served by GitHub Releases; this site hosts none.

**That the file is the one GitHub published:** compare its SHA-256 with the one above (click it
to copy):

```powershell
Get-FileHash .\MCS_<version>_x64-setup.exe -Algorithm SHA256
```

On macOS or Linux, in Terminal, from the folder you saved it to (`cd ~/Downloads`):

```sh
shasum -a 256 MCS_<version>_aarch64.dmg
```

**That it was built by this repository's GitHub Actions**, from a commit you can look up: check
its build attestation with the [GitHub CLI](https://cli.github.com/). It prints the commit and
the workflow that built the file, and fails if the file was changed or built anywhere else.

```powershell
gh attestation verify .\MCS_<version>_x64-setup.exe --repo Mat-Map-Lab/MCS
```

On macOS or Linux:

```sh
gh attestation verify MCS_<version>_aarch64.dmg --repo Mat-Map-Lab/MCS
```

In each command, put the name of the file you downloaded.

Releases up to 0.1.1 have no attestation: check their SHA-256 only. On a PC with no internet
connection, download the attestation elsewhere first
(`gh attestation download <file> --repo Mat-Map-Lab/MCS`) and pass it with `--bundle`.

::: info Windows SmartScreen
The installer isn't code-signed yet, so Windows may show "Windows protected your PC". Check the
file as above first, then choose **More info** → **Run anyway**.
:::

::: info macOS: "Apple could not verify…"
The macOS app isn't signed by Apple or notarized yet, so macOS won't open it the first time.
Pick the `aarch64` file for Apple Silicon (M1 and newer), `x64` for Intel (Apple menu > **About
This Mac** says which). Check the file as above first (its SHA-256 and its attestation), then
drag MCS into Applications and open it once; when macOS refuses, open **System Settings** →
**Privacy & Security** and choose **Open Anyway**.
:::
