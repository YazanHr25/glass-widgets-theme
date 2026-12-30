# Installs the widgets for this Windows user only. No administrator rights, no download. uninstall.ps1 takes it all back.
# -Light: the settings for weak PCs. -Test <folder>: everything goes into that folder, and Windows is not touched.
param([switch]$Light, [string]$Test)
$ErrorActionPreference = 'Stop'
$place = if ($Test) { "$Test\program" } else { "$env:LOCALAPPDATA\Programs\Glass-Widgets" }
$data = if ($Test) { "$Test\data" } else { "$env:LOCALAPPDATA\Smooth" }
$exe = "$place\utility-widgets.exe"; $cfg = "$data\config.toml"

if ([Environment]::OSVersion.Version.Build -lt 22000) { 'STOP: this needs Windows 11.'; exit 1 }
if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') { 'STOP: this needs a 64-bit Intel or AMD PC.'; exit 1 }
$want = (Get-Content "$PSScriptRoot\SHA256.txt").Trim()
if ((Get-FileHash "$PSScriptRoot\utility-widgets.exe").Hash -ne $want) { 'STOP: utility-widgets.exe is damaged or not the original. Download it again.'; exit 1 }

# A running copy, also of the original Smooth, has to end first: it would write its settings over the new ones.
if (-not $Test) {
    Start-Process "$PSScriptRoot\utility-widgets.exe" -ArgumentList '--quit' -Wait
    for ($i = 0; $i -lt 20 -and (Get-Process utility-widgets, smooth -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
    if (Get-Process utility-widgets, smooth -ErrorAction SilentlyContinue) { 'STOP: the widgets are still running. Close them and try again.'; exit 1 }
}

New-Item -ItemType Directory -Force $place, $data | Out-Null
foreach ($f in 'utility-widgets.exe', 'wallpaper-wide.png', 'wallpaper-tall.png', 'wallpaper.ps1', 'uninstall.ps1') { Copy-Item "$PSScriptRoot\$f" $place -Force; Unblock-File "$place\$f" }
Copy-Item "$PSScriptRoot\..\Uninstall.cmd" $place -Force; Copy-Item "$PSScriptRoot\..\LICENSE" $place -Force

# Settings that were there before are kept once and come back with uninstall.ps1.
if ((Test-Path $cfg) -and -not (Test-Path "$cfg.before-theme") -and -not (Test-Path "$place\installed.txt")) { Copy-Item $cfg "$cfg.before-theme" }
Copy-Item "$PSScriptRoot\settings-$(if ($Light) { 'light' } else { 'full' }).toml" $cfg -Force
'yes' | Set-Content "$place\installed.txt"

# The pictures of the desktop as they were are copied, because Windows writes over its own copy.
. "$PSScriptRoot\wallpaper.ps1"
if (-not (Test-Path "$place\before.json")) {
    $n = 0
    $old = @([Wall]::All() | ForEach-Object {
        $n++; $copy = ''
        if ($_.Picture -and (Test-Path -LiteralPath $_.Picture)) { $x = [IO.Path]::GetExtension($_.Picture); if (-not $x) { $x = '.jpg' }; $copy = "$place\before-$n$x"; Copy-Item -LiteralPath $_.Picture $copy -Force }
        [pscustomobject]@{ Id = $_.Id; Picture = $copy }
    })
    ConvertTo-Json $old | Set-Content "$place\before.json" -Encoding UTF8
}

foreach ($dir in $(if ($Test) { $Test } else { [Environment]::GetFolderPath('Desktop'); [Environment]::GetFolderPath('Programs') })) {
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut("$dir\Widgets.lnk")
    $s.TargetPath = $exe; $s.WorkingDirectory = $place; $s.Save()
}
if (-not $Test) {
    [Wall]::All() | ForEach-Object { [Wall]::Set($_.Id, "$place\wallpaper-$(if ($_.Wide) { 'wide' } else { 'tall' }).png") }
    Remove-Item "$data\turned-off.txt" -ErrorAction SilentlyContinue
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Smooth -Value "`"$exe`" --signin"
    Start-Process $exe -WorkingDirectory $place
    Start-Sleep -Seconds 4
    if (-not (Get-Process utility-widgets -ErrorAction SilentlyContinue)) { 'The widgets did not start. Run Uninstall.cmd to get everything back.'; exit 1 }
}
'DONE. The bar is at the bottom of the screen now. You can delete the downloaded folder.'
