#!/usr/bin/env bash
# Fails on a shell feature macOS lacks, in the scripts macOS runs: CI runs scripts/check.sh (and the
# scripts it calls, and the tests' fixture scripts) on macOS, where /bin/bash is 3.2 and the tools are
# BSD's; scripts/install.sh runs on users' Macs. Linux has bash 5 and GNU tools, so without this a
# bash-4 builtin or a GNU-only flag passes every local check and fails only on macOS CI. Comment lines
# are not read. Run by scripts/check.sh first; this file is not scanned (it holds the patterns), and it
# must itself run on bash 3.2.
#
# usage: scripts/portable.sh [FILE...]   (default: scripts/*.sh and the shell scripts of tests/fixtures)
set -euo pipefail
cd "$(dirname "$0")/.."

# One "ERE<TAB>why" per line, matched against every line but comment lines and lines that end in a
# `# portable: <why it is safe>` note (a guarded use, such as a fallback to shasum). $C is a command's
# position: a line's start or after | ; & ( { $( && || then do else, then any VAR=value prefixes.
C='(^|[|;&({]|[$][(]|then|do|else)[[:space:]]*([A-Za-z_][A-Za-z0-9_]*=[^[:space:]]*[[:space:]]+)*'
PATTERNS="${C}(mapfile|readarray)	bash 4: read into an array with a while-read loop
${C}(declare|local|typeset) +-[a-zA-Z]*[An]	bash 4: no associative arrays or namerefs
\\$\\{[[:alnum:]_]+(\\[[^]]*\\])?(,,?|\\^\\^?)[^}]*\\}	bash 4: case conversion; use tr
\\$\\{[^}]*@[QEPAaKkUuL]\\}	bash 4.4: no \${x@op} transformations
&>>|[|]&	bash 4: no &>> or |&; spell out >>f 2>&1 or 2>&1 |
${C}coproc	bash 4: no coproc
shopt +-s +(globstar|lastpipe|autocd|direxpand)	bash 4: no such shopt
\\[\\[ +-v 	bash 4.2: no [[ -v ]]; use \${x+set}
EPOCH(SECONDS|REALTIME)	bash 5: use date +%s
${C}wait +-n	bash 4.3: no wait -n
\\[-[0-9]+\\]\\}	bash 4.3: no negative array index
${C}sed( +-[a-zA-Z]+)* +-[a-zA-Z]*i([[:space:]]|$)	GNU and BSD sed -i differ (-i.bak is the same in both); write a temp file and mv it
${C}grep( +-[a-zA-Z]+)* +-[a-zA-Z]*P	BSD grep has no -P; use -E
${C}(date +-d|stat +-c|xargs +-r|base64 +-w|mktemp +-p|du +-b|cp +-[a-zA-Z]*T)	GNU-only flag
${C}find [^|;]*-printf	BSD find has no -printf
${C}(head|tail) +-[nc] +-[0-9]	GNU-only negative count
${C}(timeout|nproc|md5sum|sha1sum|sha256sum|sha512sum|tac|numfmt)([[:space:];|&)]|$)	not on macOS (sha256sum: macOS 15+ only)"

files=("$@")
if [ ${#files[@]} -eq 0 ]; then
    files=(scripts/*.sh)
    while IFS= read -r f; do
        head -n 1 "$f" | grep -qE '^#!.*(/|env +)(ba)?sh( |$)' && files+=("$f")
    done < <(find crates -path '*/tests/fixtures/*' -type f -size -64k | LC_ALL=C sort)
fi

found=0
for f in "${files[@]}"; do
    [ "$f" = scripts/portable.sh ] && continue
    while IFS= read -r p; do
        re=${p%%	*}
        why=${p#*	}
        # grep -n numbers the file's lines; the comment lines are dropped after numbering.
        hits=$(grep -nE -- "$re" "$f" | grep -vE '^[0-9]+:[[:space:]]*#' | grep -vE '# portable: .' || true)
        if [ -n "$hits" ]; then
            printf '%s\n' "$hits" | while IFS= read -r h; do printf '%s:%s   <- %s\n' "$f" "$h" "$why"; done >&2
            found=1
        fi
    done <<<"$PATTERNS"
done
if [ "$found" -ne 0 ]; then
    echo "portable: macOS runs bash 3.2 and BSD tools; rewrite the lines above" >&2
    exit 1
fi
echo "portable: ${#files[@]} scripts use nothing macOS lacks"
