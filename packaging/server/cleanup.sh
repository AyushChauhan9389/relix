#!/usr/bin/env bash
# Frees space on the server before a deploy builds there: deletes update files no manifest names
# that are over an hour old (earlier releases' installers, all still on GitHub; a release being
# uploaded right now isn't in a manifest yet), and the build's incremental cache. Prints disk use
# before and after. Manifests are pretty-printed JSON ("file": "name"), so the match allows spaces;
# if manifests exist but none names a file, it deletes nothing.
set -euo pipefail
HOST=${RELIX_HOST:-root@relix.carbonkit.tech}
ssh "$HOST" 'set -eu
df -h / | tail -1
cd /var/lib/relix/updates 2>/dev/null && {
  keep=$(cat *.json 2>/dev/null | grep -oE "\"file\" *: *\"[^\"]*\"" | sed -E "s/.*\"([^\"]*)\"$/\1/" | sort -u || true)
  if ls *.json >/dev/null 2>&1 && [ -z "$keep" ]; then
    echo "manifests name no files: not deleting anything"
  else
    n=0
    for f in $(find . -maxdepth 1 -type f ! -name "*.json" -mmin +60 -printf "%f\n"); do
      printf "%s\n" "$keep" | grep -qxF -- "$f" && continue
      rm -f -- "$f" && n=$((n + 1))
    done
    echo "removed $n old update files"
  fi
}
rm -rf /opt/relix-src/target/release/incremental
df -h / | tail -1'
