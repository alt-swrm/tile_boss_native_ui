#!/bin/sh
# Checks that a Windows build imports only DLLs every Windows 10+ has (the
# counterpart of tool/check_elf.sh): no VC++ runtime, no UCRT DLLs (the CRT
# is linked statically), nothing from outside System32.
#   tool/win/check_pe.sh target/xwin/x86_64-pc-windows-msvc/release/tile-boss.exe
set -eu
exe=$1
readobj=$(command -v llvm-readobj || ls /usr/bin/llvm-readobj-* 2>/dev/null | sort -V | tail -1 || true)
[ -n "$readobj" ] || { echo "check_pe: llvm-readobj not found" >&2; exit 2; }
dlls=$("$readobj" --coff-imports "$exe" | sed -n 's/^ *Name: //p' | sort -fu)
[ -n "$dlls" ] || { echo "check_pe: no imports read from $exe" >&2; exit 2; }
bad=0
for d in $dlls; do
  case $(echo "$d" | tr 'A-Z' 'a-z') in
    kernel32.dll|kernelbase.dll|ntdll.dll|user32.dll|gdi32.dll|comctl32.dll|comdlg32.dll|\
    shell32.dll|shlwapi.dll|ole32.dll|oleaut32.dll|advapi32.dll|uxtheme.dll|dwmapi.dll|\
    d2d1.dll|dwrite.dll|windowscodecs.dll|shcore.dll|bcrypt.dll|bcryptprimitives.dll|combase.dll|\
    ws2_32.dll|userenv.dll|imm32.dll|api-ms-win-core-*.dll)
      echo "  ok   $d" ;;
    *)
      echo "  BAD  $d"; bad=1 ;;
  esac
done
if [ $bad = 1 ]; then
  echo "check_pe: $exe imports DLLs outside the allowed system set" >&2
  exit 1
fi
echo "check_pe: $exe OK (system DLLs only, static CRT)"
