#!/usr/bin/env bash
# Retries a command that depends on the network (downloads, package managers, Apple and
# signing services). Default: 3 attempts, waiting 15s and then 30s between them.
#
#   bash scripts/ci/retry.sh <command> [args...]
#   source scripts/ci/retry.sh; retry <command> [args...]
#
# BGDESK_RETRY_ATTEMPTS and BGDESK_RETRY_DELAY (first wait, in seconds) override the defaults.
# Only wrap commands that are safe to run again: a retry repeats the whole command.

retry() {
  local attempts="${BGDESK_RETRY_ATTEMPTS:-3}" delay="${BGDESK_RETRY_DELAY:-15}" attempt=1 status
  while true; do
    if "$@"; then
      return 0
    else
      status=$?
    fi
    if (( attempt >= attempts )); then
      echo "[retry] falhou após $attempt tentativa(s) (código $status): $*" >&2
      return "$status"
    fi
    echo "[retry] tentativa $attempt/$attempts falhou (código $status); nova tentativa em ${delay}s: $*" >&2
    sleep "$delay"
    attempt=$((attempt + 1))
    delay=$((delay * 2))
  done
}

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  retry "$@"
fi
