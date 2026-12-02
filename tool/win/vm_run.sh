#!/bin/bash
# Runs a Windows build on a test VM's desktop and fetches the results.
#   tool/win/vm_run.sh EXE OUTDIR NAME 'TB_SCRIPT steps' [VAR=value ...]
# Steps may use %OUT% for the run's output folder on the VM, e.g.
#   tool/win/vm_run.sh target/xwin/x86_64-pc-windows-msvc/debug/tile-boss.exe \
#     dist/win-run menubar 'wait:1500;shot:%OUT%\photos.png;quit' TB_WIN_CHROME=menubar
# The app runs in the logged-on console session (a scheduled task marked
# interactive), so it is visible and has a real desktop; ssh alone would
# start it in a service session without one. Logs and PNGs land in
# OUTDIR/NAME/, plus vm.png (a virsh screenshot of the whole screen).
# VM: TB_VM (default win22_3, ssh user administrator, same libvirt name).
set -euo pipefail
exe=$1 out=$2 name=$3 script=$4; shift 4
vm=${TB_VM:-win22_3}
host=administrator@$vm
dir='C:\tb'
win_out="$dir\\out\\$name"
ps() { ssh -q -o BatchMode=yes "$host" "$@" 2>/dev/null; }

ps "New-Item -Force -ItemType Directory '$win_out' | Out-Null; Remove-Item -Force -ErrorAction SilentlyContinue '$win_out\\*'"
scp -q "$exe" "$host:C:/tb/tile-boss.exe" 2>/dev/null
# The run: environment, the app with its output in a log, a done marker.
{
  echo '@echo off'
  echo "set TB_DATA_DIR=$win_out\\data"
  echo "set TB_SCRIPT=${script//%OUT%/$win_out}"
  for kv in "$@"; do echo "set $kv"; done
  echo "\"$dir\\tile-boss.exe\" > \"$win_out\\log.txt\" 2>&1"
  echo "echo %ERRORLEVEL% > \"$win_out\\done.txt\""
} | sed 's/$/\r/' > "/tmp/claude-1000/tb-run-$name.cmd"
scp -q "/tmp/claude-1000/tb-run-$name.cmd" "$host:C:/tb/run.cmd" 2>/dev/null
rm -f "/tmp/claude-1000/tb-run-$name.cmd"
ps "schtasks /Create /F /TN tb-run /TR '$dir\\run.cmd' /SC ONCE /ST 00:00 /IT /RU administrator | Out-Null; schtasks /Run /TN tb-run | Out-Null"
# Wait for the done marker (2 min at most).
for _ in $(seq 120); do
  if ps "Test-Path '$win_out\\done.txt'" | grep -q True; then break; fi
  sleep 1
done
mkdir -p "$out/$name"
virsh screenshot "$vm" "$out/$name/vm.ppm" >/dev/null 2>&1 \
  && python3 -c "import sys; from PIL import Image; Image.open(sys.argv[1]).save(sys.argv[2])" \
       "$out/$name/vm.ppm" "$out/$name/vm.png" 2>/dev/null && rm -f "$out/$name/vm.ppm" || true
scp -q "$host:C:/tb/out/$name/*" "$out/$name/" 2>/dev/null || true
if ! [ -f "$out/$name/done.txt" ]; then
  echo "vm_run $name: no result after 2 minutes (still running?)" >&2
  ps "Stop-Process -Name tile-boss -Force -ErrorAction SilentlyContinue"
  exit 1
fi
echo "vm_run $name: exit $(tr -d ' \r\n' < "$out/$name/done.txt"), results in $out/$name"
