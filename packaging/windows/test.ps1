# Tests the Windows packages by installing them: build.yml runs it on GitHub's throwaway PC only,
# never on yours (it installs and removes MCS, and writes to its data folders).
#
#   packaging/windows/test.ps1 -Phase <phase> -Package <target>\package -Out <folder for pictures>
#
# In phases, each a step of the job, so that one that never ends is named even without its log: old,
# update, start, remove, portable. MCS 0.10.0, the last with the old installer, then this one over it: one MCS stays, where it was,
# with the user's files untouched; it starts; it opens .mission files; it uninstalls and leaves
# those files. Then the portable zip starts too, offline.
param(
  [Parameter(Mandatory)][ValidateSet('old', 'update', 'start', 'remove', 'portable')][string]$Phase,
  [Parameter(Mandatory)][string]$Package,
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Only for GitHub Actions: it would replace the MCS on this PC.' }

$old = @{
  Url    = 'https://github.com/Mat-Map-Lab/MCS/releases/download/v0.10.0/MCS_0.10.0_x64-setup.exe'
  Sha256 = '62cc1ffce68c5f44e5ade20e56f02f3ee57f36debeb1cc5291a3886cb1ced5cb'
}
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$work = (New-Item -ItemType Directory -Force (Join-Path $env:RUNNER_TEMP 'mcs-test')).FullName

function Check([string]$what, [bool]$ok) {
  if (-not $ok) { throw "FAILED: $what" }
  Write-Host "ok: $what"
}
# $with: the arguments as one line. NSIS reads its own (/S, _?=) unquoted.
function Run([string]$exe, [string]$with) {
  Write-Host "$(Get-Date -Format HH:mm:ss) > $exe $with"
  $p = Start-Process -FilePath $exe -ArgumentList $with -PassThru
  $null = $p.Handle # else PowerShell loses the exit code
  if (-not $p.WaitForExit(120000)) { $p.Kill(); throw "$exe did not end within 2 minutes" }
  if ($p.ExitCode -ne 0) { throw "$exe ended with $($p.ExitCode)" }
}
# Every uninstall entry of an MCS, for this user or all, 64- or 32-bit.
function Entries {
  $under = 'Microsoft\Windows\CurrentVersion\Uninstall\*'
  Get-ItemProperty "HKCU:\Software\$under", "HKLM:\Software\$under", "HKLM:\Software\WOW6432Node\$under" -ErrorAction SilentlyContinue |
    Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like 'MCS*' }
}
# MCS's shortcuts: Start menu and desktop, for this user and all.
function Shortcuts {
  'Programs', 'CommonPrograms', 'DesktopDirectory', 'CommonDesktopDirectory' |
    ForEach-Object { Get-ChildItem ([Environment]::GetFolderPath($_)) -Recurse -Filter 'MCS*.lnk' }
}
# Draws the window with Windows' software GPU and saves a picture of it.
function Start-Mcs([string]$exe, [string]$picture) {
  $dir = (New-Item -ItemType Directory -Force (Join-Path $work ([guid]::NewGuid()))).FullName
  Set-Content -Path "$dir\network.json" -Value '{"state":"off"}' -Encoding ascii
  $env:MCS_NETWORK_FILE = "$dir\network.json"
  $env:MCS_NATIVE_LAYOUT = "$dir\layout.json"
  $env:MCS_NATIVE_SETTINGS = "$dir\settings.json"
  $env:MCS_NATIVE_LOG = "$dir\app.log"
  $env:MCS_LOGIC_FILE = "$dir\logic.json"
  $env:MCS_SERVICES_DIR = "$dir\services"
  $env:MCS_DATA_DIR = "$dir\data"
  $clock = [Diagnostics.Stopwatch]::StartNew()
  try { Run $exe "--fake-tiles --screen flight --screenshot `"$picture`"" }
  catch { Get-Content "$dir\app.log" -ErrorAction SilentlyContinue; throw }
  $seconds = [math]::Round($clock.Elapsed.TotalSeconds, 1)
  # A window that stayed empty makes a picture of a few kB.
  Check "it draws its window ($seconds s from start to end)" ((Test-Path $picture) -and (Get-Item $picture).Length -gt 20000)
}

$setup = (Get-Item "$Package\nsis\MCS_*_x64-setup.exe").FullName
$Version = [regex]::Match($setup, 'MCS_([^\\]+)_x64-setup\.exe$').Groups[1].Value
# What the phase before found.
$saved = "$work\found.json"
if (Test-Path $saved) { $was = Get-Content $saved -Raw | ConvertFrom-Json }
function KeptAll([string]$when) {
  foreach ($f in $was.kept) { Check "$when, $f is untouched" ((Test-Path $f) -and (Get-Content $f) -eq "kept: $f") }
}

switch ($Phase) {
  'old' {
    # ---- 0.10.0, and files a user would have
    $oldSetup = Join-Path $work 'old-setup.exe'
    Invoke-WebRequest $old.Url -OutFile $oldSetup
    Check 'the 0.10.0 setup is the released one' ((Get-FileHash $oldSetup -Algorithm SHA256).Hash -eq $old.Sha256)
    Run $oldSetup '/S'
    $before = @(Entries)
    Check '0.10.0 has one uninstall entry' ($before.Count -eq 1)
    Check 'it is 0.10.0' ($before[0].DisplayVersion -eq '0.10.0')
    $folder = $before[0].InstallLocation.Trim('"')
    Write-Host "0.10.0 is in $folder, entry $($before[0].PSPath)"
    $kept = @(
      "$env:LOCALAPPDATA\MCS\network.json", "$env:LOCALAPPDATA\MCS\logic.json", "$env:LOCALAPPDATA\MCS\params\mine.txt",
      "$env:LOCALAPPDATA\com.mcs.app\EBWebView\Default\mine.txt", "$folder\my own file.txt")
    foreach ($f in $kept) {
      New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
      Set-Content -Path $f -Value "kept: $f"
    }
    $oldFiles = @(Get-ChildItem $folder -Recurse -File | ForEach-Object { $_.FullName.Substring($folder.Length + 1) })
    $oldLinks = @(Shortcuts | ForEach-Object FullName)
    $hive = if ($before[0].PSPath -like '*HKEY_LOCAL_MACHINE*') { 'HKLM:' } else { 'HKCU:' }
    $data = (Get-ItemProperty "$hive\Software\MCS").DataFolder
    Check "0.10.0 recorded a map data folder ($data)" ([bool]$data)
    @{ folder = $folder; entry = $before[0].PSPath; hive = $hive; data = $data; kept = $kept; files = $oldFiles; links = $oldLinks } |
      ConvertTo-Json | Set-Content $saved
  }
  'update' {
    # ---- this version over it
    $folder = $was.folder; $hive = $was.hive
    Run $setup '/S'
    $now = @(Entries)
    Check 'still one uninstall entry' ($now.Count -eq 1)
    Check 'the same one' ($now[0].PSPath -eq $was.entry)
    Check "it is $Version" ($now[0].DisplayVersion -eq $Version)
    Check 'in the same folder' ($now[0].InstallLocation.Trim('"') -eq $folder)
    Check 'the same map data folder' ((Get-ItemProperty "$hive\Software\MCS").DataFolder -eq $was.data)
    KeptAll 'after the upgrade'
    foreach ($f in 'mcs.exe', 'LICENSE.txt', 'THIRD-PARTY-NOTICES.txt', 'bin\mcs-convert.exe', 'bin\mcs-flash.exe', 'sitl\ArduPlane.exe', 'sitl\NOTICE.txt', 'uninstall.exe') {
      Check "$f is installed" (Test-Path "$folder\$f")
    }
    $shipped = & "$env:SystemRoot\System32\tar.exe" -tf "$Package\portable\MCS_${Version}_x64-portable.zip" | ForEach-Object { ($_ -split '/', 2)[1] -replace '/', '\' }
    $left = @($was.files | Where-Object { $_ -notin $shipped -and $_ -notin 'uninstall.exe', 'my own file.txt' -and (Test-Path "$folder\$_") })
    Check "nothing of 0.10.0 is left behind ($($left -join ', '))" ($left.Count -eq 0)
    Check 'mcs.exe has the version' ((Get-Item "$folder\mcs.exe").VersionInfo.ProductVersion -like "$($Version.Split('-')[0])*")
    $classes = "$hive\Software\Classes"
    Check '.mission files are MCS plans' ((Get-ItemProperty "$classes\.mission").'(default)' -eq 'MCS plan')
    Check 'and open in this MCS' ((Get-ItemProperty "$classes\MCS plan\shell\open\command").'(default)' -eq "`"$folder\mcs.exe`" `"%1`"")
    $links = @(Shortcuts | ForEach-Object FullName)
    Check "the same shortcuts ($($links -join ', '))" ($links.Count -gt 0 -and ($links -join '|') -eq ($was.links -join '|'))
    foreach ($l in $links) { Check "$l starts this MCS" ((New-Object -ComObject WScript.Shell).CreateShortcut($l).TargetPath -eq "$folder\mcs.exe") }
    Run "$folder\bin\mcs-convert.exe" '--help'
    Run "$folder\bin\mcs-flash.exe" '--help'
  }
  'start' { Start-Mcs "$($was.folder)\mcs.exe" "$Out\installed.png" }
  'remove' {
    $folder = $was.folder; $classes = "$($was.hive)\Software\Classes"
    # ---- removed
    # The uninstaller copies itself elsewhere and returns at once; `_?=` makes it run in place, and wait.
    Run "$folder\uninstall.exe" "/S _?=$folder"
    Check 'no uninstall entry is left' (@(Entries).Count -eq 0)
    Check 'the program is gone' (-not (Test-Path "$folder\mcs.exe") -and -not (Test-Path "$folder\sitl") -and -not (Test-Path "$folder\bin"))
    Check 'the file type is gone' (-not (Test-Path "$classes\MCS plan"))
    Check 'the shortcuts are gone' (@(Shortcuts).Count -eq 0)
    KeptAll 'after uninstalling'
  }
  'portable' {
    # ---- the portable zip
    Expand-Archive "$Package\portable\MCS_${Version}_x64-portable.zip" "$work\portable"
    $portable = "$work\portable\MCS_${Version}_x64-portable"
    Check 'the portable MCS starts offline' ((Get-Content "$portable\mcs-policy.json" -Raw | ConvertFrom-Json).network.value -eq 'off')
    Start-Mcs "$portable\mcs.exe" "$Out\portable.png"
  }
}
Write-Host "Passed: $Phase"
