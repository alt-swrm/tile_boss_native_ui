#!/bin/bash
# Fail unless the binary needs only basic libc libraries and glibc <= 2.31.
set -euo pipefail
bin=$1
allowed='^(libc\.so\.6|libm\.so\.6|libdl\.so\.2|libpthread\.so\.0|libgcc_s\.so\.1|ld-linux-x86-64\.so\.2)$'
needed=$(readelf -d "$bin" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p')
bad=$(echo "$needed" | grep -Ev "$allowed" || true)
if [ -n "$bad" ]; then
  echo "check_elf: $bin links unexpected libraries:" $bad >&2
  exit 1
fi
max=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -1)
if [ "$(printf '%s\n' "$max" 2.31 | sort -V | tail -1)" != 2.31 ]; then
  echo "check_elf: $bin needs GLIBC_$max (> 2.31)" >&2
  exit 1
fi
echo "check_elf: OK — needs" $needed "(glibc <= $max)"
