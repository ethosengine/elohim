# Sourced by the Bash fixtures. Keep cleanup in the same EXIT trap so an early
# exit (including an explicit exit in sourced code) reports before cleanup.
hc_test_scenario='fixture execution'
hc_test_block_failed() {
  printf 'FAIL %s: %s\n' "${0##*/}" "$1" >&2
  fail=1
}
hc_test_cleanup() { :; }
hc_test_report() {
  local status="$1"
  # The aggregating fixtures already printed each failed assertion or block.
  if (( status != 0 )) && [[ "$2" != 'exit "$fail"' && "$2" != 'exit $fail' ]]; then
    printf 'FAIL %s: %s (exit %s at %s)\n' "${0##*/}" "$hc_test_scenario" "$status" "${2%%$'\n'*}" >&2
  fi
  hc_test_cleanup
}
trap 'hc_test_report "$?" "$BASH_COMMAND"' EXIT
