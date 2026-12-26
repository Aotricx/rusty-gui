# shellcheck shell=sh
# Gives one run a temporary folder of its own, "$run_folder", that goes when the run ends, also when
# it is stopped. dev.sh reads this in the shell that runs the command, here or on the build host.
#
# On the disk, because /tmp is often kept in memory and fills it. Short, because tests put Unix
# sockets below it. The number of the shell is written into it, so that a later run can remove what
# a killed one left. The same file is in Rusty GUI and in Symbiotes.
case "$(uname -s)" in
  Linux) run_base=/var/tmp ;;
  *) run_base=/tmp ;; # On the disk there.
esac

# Whether a program still has the folder $1 in its variables. macOS shows its arguments, and the
# variables of what does not belong to the system. Those of other people stay unread.
run_in_use() {
  if [ -d /proc/self ]; then
    [ -n "$(grep -lsF -- "$1" /proc/[0-9]*/environ 2>/dev/null || true)" ]
  else
    case "$(ps -axEww -o command= 2>/dev/null)" in *"$1"*) return 0 ;; *) return 1 ;; esac
  fi
}

# Tests make folders that not even their owner may change.
run_remove() {
  chmod -R u+rwX "$1" 2>/dev/null || true
  rm -rf -- "$1" 2>/dev/null || true
}

# A folder without a number is from something else and stays.
# The slash, because /tmp is a link on macOS.
find "$run_base/" -maxdepth 1 -type d -name 'sb.*' -user "$(id -u)" 2>/dev/null | while IFS= read -r run_old; do
  run_old="$run_base/${run_old##*/}"
  run_shell="$(cat "$run_old/run" 2>/dev/null || true)"
  case "$run_shell" in '' | *[!0-9]*) continue ;; esac
  if kill -0 "$run_shell" 2>/dev/null || run_in_use "$run_old"; then continue; fi
  run_remove "$run_old"
done || true

run_folder="$(mktemp -d "$run_base/sb.XXXXXX")" || exit 1
echo "$$" > "$run_folder/run"

run_leave() {
  # A program that still holds the output keeps the connection open for as long as it lives.
  if [ -n "${run_far:-}" ] && [ -f scripts/left-behind.sh ]; then
    bash scripts/left-behind.sh output > "$run_folder/left" || true
    if [ -s "$run_folder/left" ]; then
      echo "== left running with the output of this run, stopped now:"
      cat "$run_folder/left"
    fi
  fi
  run_remove "$run_folder"
}
trap run_leave EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
