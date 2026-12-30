# Takes back what install.ps1 did: bar, start with Windows, shortcuts, desktop picture, earlier settings, program files.
param([string]$Test)
$ErrorActionPreference = 'Stop'
$place = if ($Test) { "$Test\program" } else { "$env:LOCALAPPDATA\Programs\Glass-Widgets" }
$data = if ($Test) { "$Test\data" } else { "$env:LOCALAPPDATA\Smooth" }
$exe = "$place\utility-widgets.exe"; $cfg = "$data\config.toml"
if (-not (Test-Path "$place\installed.txt")) { 'Nothing to do: the widgets are not installed.'; exit }

if (-not $Test) {
    # --restore gives the Windows taskbar and the desktop icons back, --forget ends the start with Windows.
    foreach ($a in '--quit', '--restore', '--forget') { Start-Process $exe -ArgumentList $a -Wait }
    for ($i = 0; $i -lt 20 -and (Get-Process utility-widgets -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
}
foreach ($dir in $(if ($Test) { $Test } else { [Environment]::GetFolderPath('Desktop'); [Environment]::GetFolderPath('Programs') })) {
    $lnk = "$dir\Widgets.lnk"
    if ((Test-Path $lnk) -and (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath -eq $exe) { Remove-Item $lnk }
}
if (Test-Path "$cfg.before-theme") { Move-Item "$cfg.before-theme" $cfg -Force }

$keep = $false
if ((Test-Path "$place\before.json") -and -not $Test) {
    . "$place\wallpaper.ps1"
    $here = @([Wall]::All())
    foreach ($o in @(Get-Content "$place\before.json" -Raw | ConvertFrom-Json)) {
        if ($o.Picture -and (Test-Path -LiteralPath $o.Picture) -and ($here.Id -contains $o.Id)) { [Wall]::Set($o.Id, $o.Picture); $keep = $true }
    }
}
# The old picture stays where it is, since Windows may read it again.
foreach ($f in 'utility-widgets.exe', 'wallpaper-wide.png', 'wallpaper-tall.png', 'wallpaper.ps1', 'uninstall.ps1', 'Uninstall.cmd', 'LICENSE', 'installed.txt', 'before.json') { Remove-Item "$place\$f" -ErrorAction SilentlyContinue }
if (-not $keep) { Get-ChildItem $place -Filter 'before-*' | Remove-Item; if (-not (Get-ChildItem $place)) { Remove-Item $place } }
"DONE. Windows is as before. Notes and to-dos are still in $data."
