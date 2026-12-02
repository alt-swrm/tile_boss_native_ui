# The portable zip from a release exe on Windows (CI), the same layout as
# tool/win/build_release.sh makes from Linux, then a smoke test of the
# unzipped copy: it starts, saves an album and opens it from argv.
#
#   pwsh tool/win/package.ps1 -Exe target\release\tile-boss.exe -Arch x64 [-Out dist\win]
param(
  [Parameter(Mandatory)][string]$Exe,
  [Parameter(Mandatory)][ValidateSet("x64", "arm64")][string]$Arch,
  [string]$Out = "dist\win"
)
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches.Groups[1].Value
$pkg = "TileBoss-$version-windows-$Arch"
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = Resolve-Path $Out
$stage = Join-Path ([IO.Path]::GetTempPath()) "tb-pkg-$PID"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory "$stage\$pkg" | Out-Null
Copy-Item $Exe "$stage\$pkg\TileBoss.exe"
foreach ($f in @(@("data\win\README.txt", "README.txt"), @("LICENSE", "LICENSE.txt"), @("NOTICE", "NOTICE.txt"))) {
  $text = (Get-Content -Raw "$root\$($f[0])") -replace "`r?`n", "`r`n"
  [IO.File]::WriteAllText("$stage\$pkg\$($f[1])", $text)
}
$zip = "$Out\$pkg.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path "$stage\$pkg" -DestinationPath $zip
Remove-Item -Recurse -Force $stage
Write-Host "$zip ($([math]::Round((Get-Item $zip).Length / 1MB, 1)) MB)"

# Smoke test of what users get.
$try = Join-Path ([IO.Path]::GetTempPath()) "tb-try-$PID"
if (Test-Path $try) { Remove-Item -Recurse -Force $try }
Expand-Archive $zip $try
$app = "$try\$pkg\TileBoss.exe"
$info = (Get-Item $app).VersionInfo
if ($info.ProductVersion -ne $version -or $info.FileDescription -ne "Tile Boss") {
  throw "version info: '$($info.FileDescription)' '$($info.ProductVersion)', want 'Tile Boss' '$version'"
}
$env:TB_DATA_DIR = "$try\data"
function Run($script, $argv) {
  $env:TB_SCRIPT = $script
  $a = @{ FilePath = $app; PassThru = $true; RedirectStandardError = "$try\log.txt" }
  if ($argv) { $a.ArgumentList = "`"$argv`"" }
  $p = Start-Process @a
  $null = $p.Handle  # else Windows PowerShell 5.1 reports no exit code
  if (-not $p.WaitForExit(120000)) { $p.Kill(); throw "timed out: $script" }
  if ($p.ExitCode -ne 0) { Get-Content "$try\log.txt"; throw "exit $($p.ExitCode): $script" }
}
Run "wait:500;save:$try\a.tbalbum;quit" $null
Run "wait:800;project-path:$try\argv.txt;shot:$Out\$pkg-open.png;quit" "$try\a.tbalbum"
if ((Get-Content "$try\argv.txt") -notmatch 'a\.tbalbum$') { throw "argv open: $(Get-Content "$try\argv.txt")" }
Remove-Item -Recurse -Force $try
Write-Host "smoke test OK: $pkg"
