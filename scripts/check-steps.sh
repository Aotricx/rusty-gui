#!/usr/bin/env bash
# Sourced by the full check. Runs steps side by side and reports each one as it ends.
#   step NAME COMMAND...   starts a step
#   steps_done             waits for all and returns the first failure's exit code
# A caller sets `step_logs` to a folder of its own, and `side_by_side=0` to run one at a time.
step_pids=()
step_rc=0

# A step's own compilers go with it, so an interrupted check leaves nothing running.
stop_tree() {
  local child
  for child in $(pgrep -P "$1" || true); do stop_tree "$child"; done
  kill "$1" 2>/dev/null || true
}

run_step() {
  local name="$1" log began rc=0 pid=""
  shift
  log="$step_logs/$name.log"
  began="$(date +%s)"
  trap 'if [[ -n "$pid" ]]; then stop_tree "$pid"; fi; exit 143' TERM
  "$@" > "$log" 2>&1 &
  pid=$!
  wait "$pid" || rc=$?
  # One write for a whole log, so two steps that end together stay readable.
  if [[ "$rc" == 0 ]]; then
    printf '== %s: ok, %s s\n%s\n' "$name" "$(($(date +%s) - began))" "$(grep -aE '^warning|^test result' "$log" || true)"
  else
    printf '== %s: FAILED (exit %s), %s s\n%s\n== end of %s\n' \
      "$name" "$rc" "$(($(date +%s) - began))" "$(cat "$log")" "$name"
  fi
  return "$rc"
}

step() {
  run_step "$@" &
  step_pids+=("$!")
  if [[ "${side_by_side:-1}" == 0 ]]; then wait_steps; fi
}

wait_steps() {
  local pid rc
  for pid in ${step_pids[@]+"${step_pids[@]}"}; do
    rc=0
    wait "$pid" || rc=$?
    if [[ "$step_rc" == 0 ]]; then step_rc="$rc"; fi
  done
  step_pids=()
}

steps_done() {
  wait_steps
  return "$step_rc"
}

stop_steps() {
  local pid
  for pid in ${step_pids[@]+"${step_pids[@]}"}; do
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  done
}
