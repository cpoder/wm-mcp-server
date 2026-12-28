#!/usr/bin/env bash
# Run every live suite in order; exit code = number of failing suites.
cd "$(dirname "$0")" || exit 1
failed=0
for t in test_audit test_locks test_deps test_java test_scheduler test_security test_streaming test_pkgdel; do
  out=$(python3 "$t.py" "$@" 2>&1); rc=$?
  summary=$(printf '%s\n' "$out" | grep -E 'failure\(s\)|^SKIP' | tail -1)
  printf '%-16s %s (%s PASS)\n' "$t" "${summary:-exit $rc}" "$(printf '%s\n' "$out" | grep -c '^PASS')"
  printf '%s\n' "$out" | grep '^FAIL' | cut -c1-300
  if [ $rc -ne 0 ] || printf '%s\n' "$out" | grep -q '^FAIL'; then failed=$((failed + 1)); fi
done
exit $failed
