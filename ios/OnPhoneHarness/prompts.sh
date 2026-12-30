#!/usr/bin/env bash
# Copies the prompts and rules Lens shares with the relay (shared/prompts) into the app's resources. Run it after they
# change. With --check it only says whether the copies are in step, as test.sh does.
set -euo pipefail
cd "$(dirname "$0")/../.."
for name in prompts.json rules.mjs VERSION; do
  copy="ios/Lens/Resources/prompts/$name"
  [ "$name" = VERSION ] && copy="ios/Lens/Resources/prompts/prompts-version.txt"
  if [ "${1:-}" = --check ]; then
    cmp -s "shared/prompts/$name" "$copy" || { echo "ios/Lens/Resources/prompts is not in step with shared/prompts: run ios/OnPhoneHarness/prompts.sh"; exit 1; }
  else
    mkdir -p ios/Lens/Resources/prompts && cp "shared/prompts/$name" "$copy"
  fi
done
