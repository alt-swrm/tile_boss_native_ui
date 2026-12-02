# Scripted runs of the Windows app with screenshots (TB_SCRIPT, see
# crates/tile_ui/src/testing.rs), like tool/mac/scripted_run.sh: every tab,
# export, Settings, photo browser, shortcuts, the custom size dialog; canvas
# input (drag, scroll, Shift+scroll, Ctrl+click, Album Alt-drag) through
# synthetic mouse messages. Needs a desktop session (CI runners have one;
# on the test VM use tool/win/vm_run.sh).
#
#   pwsh tool/win/scripted_run.ps1 [-Bin target\debug\tile-boss.exe] [-Out win-run]
param(
  [string]$Bin = "target\debug\tile-boss.exe",
  [string]$Out = "win-run"
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
$Bin = Resolve-Path $Bin
if (Test-Path $Out) { Remove-Item -Recurse -Force $Out }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = Resolve-Path $Out
$photo = "$root\tests\fixtures\photo.jpg"
$fail = 0

function Run($name, $script) {
  Write-Host "== $name"
  $env:TB_DATA_DIR = "$Out\data-$name"
  $env:TB_SCRIPT = $script
  $p = Start-Process $Bin -PassThru -RedirectStandardError "$Out\$name.log" -RedirectStandardOutput "$Out\$name.out"
  if (-not $p.WaitForExit(150000)) { $p.Kill(); Write-Host "FAIL: $name timed out"; return $false }
  Get-Content "$Out\$name.log" -Tail 3
  if ($p.ExitCode -ne 0) { Write-Host "FAIL: $name exited with $($p.ExitCode)"; return $false }
  return $true
}

$s = "wait:300;shot:$Out\0-empty.png;open:$photo;wait:800;shot:$Out\1-photos.png"
$s += ";tab:album;wait:500;shot:$Out\2-album.png"
$s += ";tab:spreads;select:L-c1-r1,L-c1-r2;assign;wait:500;shot:$Out\3-spreads.png"
$s += ";export:$Out\export;wait:300;result;wait:1000;shot:$Out\4-result.png"
$s += ";prefs;wait:600;shot:$Out\5-prefs.png"
$s += ";browser:$root\tests\fixtures;wait:1500;shot:$Out\6-browser.png"
$s += ";shortcuts;wait:600;shot:$Out\7-shortcuts.png"
# Closing a window must leave the main window (and the app) running.
$s += ";close;wait:300;prefs;wait:300;close;wait:300;theme:dark;wait:300;shot:$Out\7b-dark.png;theme:light"
$s += ";custom-size:L-c1-r1;wait:600;shot:$Out\8-custom-size.png;quit"
if (-not (Run "light" $s)) { $fail = 1 }
$n = @(Get-ChildItem -Recurse "$Out\export" -Filter *.jpg -ErrorAction SilentlyContinue).Count
if ($n -ne 2) { Write-Host "FAIL: $n prints exported, want 2"; $fail = 1 }

$p = "L-c1-r1"
$s = "open:$photo;wait:800;tab:spreads;select:$p,L-c1-r2;assign;wait:500;placement:$p"
$s += ";drag:$p,40,25;placement:$p;scroll:$p,-3;placement:$p;scroll:$p,2,shift;placement:$p"
$s += ";click:L-c2-r1,ctrl;wait:300;shot:$Out\10-input-spreads.png"
$s += ";tab:album;freeform:L;wait:300;placement:$p;drag:$p,40,40,alt;wait:300;placement:$p"
$s += ";shot:$Out\11-input-album.png;quit"
if (-not (Run "input" $s)) { $fail = 1 }
$log = Get-Content "$Out\input.log"
# Each step must change the placement: 4 distinct spread placements, 2 pocket rects.
$pl = @($log | Where-Object { $_ -like "placement ${p}:*" -and $_ -notlike "*None*" } | Sort-Object -Unique)
if ($pl.Count -ne 4) { Write-Host "FAIL: canvas input gave $($pl.Count) distinct placements, want 4"; $fail = 1 }
$last = $log | Where-Object { $_ -like "placement ${p}:*" } | Select-Object -Last 1
if ($last -like "*rotation_deg: 0.0 }*") { Write-Host "FAIL: Shift+scroll did not rotate"; $fail = 1 }
$pk = @($log | Where-Object { $_ -like "pocket ${p}:*" -and $_ -notlike "*None*" } | Sort-Object -Unique)
if ($pk.Count -ne 2) { Write-Host "FAIL: album drag gave $($pk.Count) distinct pocket rects, want 2"; $fail = 1 }

foreach ($f in "1-photos", "2-album", "3-spreads", "4-result", "5-prefs", "6-browser", "7-shortcuts", "7b-dark", "8-custom-size", "10-input-spreads", "11-input-album") {
  if (-not (Test-Path "$Out\$f.png") -or (Get-Item "$Out\$f.png").Length -eq 0) { Write-Host "FAIL: no $f.png"; $fail = 1 }
}
Get-ChildItem -Name $Out
exit $fail
