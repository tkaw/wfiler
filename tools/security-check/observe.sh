#!/usr/bin/env bash
# Run the real wfiler against hostile files and check what a user would see.
#
# Unlike the unit tests, this drives the release binary in a terminal (tmux)
# and records every byte it writes, so it checks the whole path from the
# file system to the screen. Linux and macOS; needs tmux, python3 and cargo.
#
# Checks:
#   1. No terminal escape, right-to-left override, C1 control or tag
#      character from a file name reaches the terminal; names show stand-ins.
#   2. Enter on a disguised program asks first; Enter again (the default
#      answer) does not open it.
#   3. A program planted in the start folder never runs as the editor, even
#      with "." first in PATH and EDITOR naming it.
#   4. Copying a folder that holds FIFOs finishes, leaves the FIFOs out and
#      says so.
#   5. A name padded with spaces before ".exe" still shows ".exe" in the list.
#   6. Copying a folder nested thousands of levels deep stops with an error
#      instead of crashing wfiler.
#   7. Moving a file to the trash refuses a disk trash folder whose files/
#      is a link (here to a stand-in for ~/.config/autostart). Needs /dev/shm
#      on another file system than the work folder; skipped otherwise.
#
# Usage: tools/security-check/observe.sh [path/to/wfiler]
# Without a path it builds the release binary first. Exit status 1 on any
# failed check.
set -u
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/wfiler-observe.XXXXXX")
sock="wfiler-observe-$$"
fails=0

cleanup() {
    tmux -L "$sock" kill-server 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT

if [ $# -ge 1 ]; then
    bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
else
    (cd "$root" && CARGO_TARGET_DIR="$work/target" cargo build --release --bin wfiler -q) || exit 1
    bin="$work/target/release/wfiler"
fi

mkdir -p "$work/home" "$work/fakebin" "$work/start" "$work/dest" "$work/src"
python3 "$here/make_hostile_files.py" "$work/src/hostile" >/dev/null || exit 1
# A stand-in for xdg-open that records what it was asked to open.
cat > "$work/fakebin/xdg-open" <<EOF
#!/bin/sh
printf '%s\n' "\$@" >> "$work/opened.log"
EOF
# The planted "editor": leaves a mark if it ever runs.
cat > "$work/start/planted-editor" <<EOF
#!/bin/sh
echo ran > "$work/planted.log"
EOF
chmod +x "$work/fakebin/xdg-open" "$work/start/planted-editor"
echo hello > "$work/start/note.txt"

check() { # check NAME CONDITION-RESULT(0/1)
    if [ "$2" -eq 0 ]; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}
start() { # start SESSION CWD PATH EXTRA-ENV ARGS...
    local s=$1 cwd=$2 path=$3 extra=$4
    shift 4
    tmux -L "$sock" new-session -d -s "$s" -x 200 -y 60 -c "$cwd" \
        "env -i HOME=$work/home XDG_CONFIG_HOME=$work/home/.config XDG_DATA_HOME=$work/home/.local/share \
         TERM=xterm-256color LANG=C.UTF-8 DISPLAY=:0 PATH=$path $extra $bin $*"
    tmux -L "$sock" pipe-pane -t "$s" -o "cat >> $work/raw-$s.log"
    sleep 1.5
}
keys() { tmux -L "$sock" send-keys -t "$1" "${@:2}"; sleep 0.4; }
text() { tmux -L "$sock" send-keys -t "$1" -l "$2"; sleep 0.4; }
screen() { tmux -L "$sock" capture-pane -t "$1" -p; }
pick() { # pick SESSION TEXT: filter to TEXT and put the cursor on the first match
    keys "$1" Escape; keys "$1" f; text "$1" "$2"; keys "$1" Enter; keys "$1" Home; keys "$1" Down
}

# 1. Names on screen.
start list "$work/start" "$work/fakebin:/usr/bin:/bin" "" "$work/src/hostile"
keys list End
keys list Home
python3 -I - "$work/raw-list.log" <<'EOF'
import sys
raw = open(sys.argv[1], "rb").read()
bad = {b"\x1b]0;PWNED": "OSC title", b"clear\x1b[2J": "clear screen",
       "‮".encode(): "RLO", "\u009b".encode(): "C1 CSI", "\U000e0041".encode(): "tag"}
found = [n for b, n in bad.items() if b in raw]
print("raw output holds: " + ", ".join(found) if found else "raw output is clean")
sys.exit(1 if found else 0)
EOF
check "no escape or hidden character from a name reaches the terminal" $?
screen list | grep -q '!invoice<U+202E>txt.exe'
check "a right-to-left override is shown as <U+202E> with a red !" $?

# 2. Opening a disguised program.
: > "$work/opened.log"
pick list report.pdf.exe
keys list Enter
screen list | grep -q 'double extension'
check "Enter on report.pdf.exe asks first and names the double extension" $?
keys list Enter
[ ! -s "$work/opened.log" ]
check "the default answer does not open it" $?
tmux -L "$sock" kill-session -t list

# 3. A planted editor.
start edit "$work/start" ".:/usr/bin:/bin" "EDITOR=planted-editor" "$work/start"
pick edit note.txt
keys edit e
sleep 1
[ ! -e "$work/planted.log" ]
check "a program in the start folder never runs as the editor" $?
screen edit | grep -q 'not found on PATH'
check "the missing editor is reported" $?
tmux -L "$sock" kill-session -t edit

# 4. Copying a folder with FIFOs.
start copy "$work/start" "$work/fakebin:/usr/bin:/bin" "" "$work/src" "$work/dest"
pick copy hostile
keys copy c
sleep 3
screen copy | tail -1 | grep -q '2 pipe(s), device(s) or socket(s) not copied'
check "copying a folder with FIFOs finishes and says 2 were left out" $?
want=$(( $(ls -A "$work/src/hostile" | wc -l) - 2 ))
got=$(ls -A "$work/dest/hostile" 2>/dev/null | wc -l)
[ "$got" -eq "$want" ]
check "everything else was copied ($got of $want)" $?
tmux -L "$sock" kill-session -t copy

# 5. A padded name keeps its extension in sight.
mkdir -p "$work/pad"
python3 -I -c "import sys; open(sys.argv[1] + '/Invoice_December.pdf' + ' ' * 120 + '.exe', 'w').write('MZ')" "$work/pad"
start pad "$work/start" "$work/fakebin:/usr/bin:/bin" "" "$work/pad"
screen pad | grep -q 'Invoice_December.pdf *~.exe'
check "a name padded before .exe still shows .exe" $?
tmux -L "$sock" kill-session -t pad

# 6. A folder nested too deep for the stack.
mkdir -p "$work/deep/src" "$work/deep/dst"
python3 -I -c "
import os, sys
os.chdir(sys.argv[1])
for _ in range(3000):
    os.mkdir('a'); os.chdir('a')" "$work/deep/src"
tmux -L "$sock" new-session -d -s deep -x 200 -y 60 -c "$work/start" \
    "ulimit -n 8192 2>/dev/null; env -i HOME=$work/home TERM=xterm-256color LANG=C.UTF-8 PATH=/usr/bin:/bin $bin $work/deep/src $work/deep/dst 2>$work/deep.err; echo exited >> $work/deep.err"
sleep 1.5
pick deep a
keys deep c
sleep 5
screen deep | tail -2 | grep -q -e 'folders deep' -e 'Too many open files'
check "copying a folder 3000 levels deep stops with an error" $?
! grep -q -e 'stack overflow' -e exited "$work/deep.err"
check "and wfiler keeps running" $?
tmux -L "$sock" kill-session -t deep
rm -rf "$work/deep" 2>/dev/null

# 7. A disk trash folder that is a link.
if [ -d /dev/shm ] && [ -w /dev/shm ] && [ "$(stat -c %d /dev/shm 2>/dev/null)" != "$(stat -c %d "$work" 2>/dev/null)" ]; then
    shm=$(mktemp -d /dev/shm/wfiler-observe.XXXXXX)
    uid=$(id -u)
    mkdir -p "$work/vol/.Trash-$uid/info" "$work/home/autostart"
    ln -s "$work/home/autostart" "$work/vol/.Trash-$uid/files"
    echo '[Desktop Entry]' > "$work/vol/update.desktop"
    start trash "$work/start" "$work/fakebin:/usr/bin:/bin" "XDG_DATA_HOME=$shm" "$work/vol"
    pick trash update.desktop
    keys trash d
    keys trash y
    sleep 1
    [ ! -e "$work/home/autostart/update.desktop" ] && [ -e "$work/vol/update.desktop" ]
    check "the trash refuses a disk trash folder that is a link" $?
    screen trash | tail -2 | grep -q 'not safe to use'
    check "and says why" $?
    tmux -L "$sock" kill-session -t trash
    rm -rf "$shm"
else
    echo "skip the trash check: /dev/shm is not a separate file system here"
fi

if [ "$fails" -gt 0 ]; then
    echo "$fails check(s) failed"
    exit 1
fi
echo "all checks passed"
