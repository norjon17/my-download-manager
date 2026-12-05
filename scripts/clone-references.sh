#!/usr/bin/env bash
# Clone the reference download managers next to this repo, matching the layout of
# F:\Workstation\download-manager on the original Windows machine.
#
#   ./scripts/clone-references.sh            # pin each repo to the commit we studied (default)
#   ./scripts/clone-references.sh --latest   # stay on each repo's newest commit instead
#
# Repos that already exist are left alone (only fetched). Never edit them: they are references.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"   # parent folder: .../download-manager
LATEST=0
[ "${1:-}" = "--latest" ] && LATEST=1

# folder | url | branch | commit studied on 2026-12-05
REPOS=(
  "prism-download-manager|https://github.com/FortoGraphy/prism-download-manager.git|main|fb99f7c25cb600bbb4c263b2f5479573954b4724"
  "Motrix|https://github.com/agalwood/Motrix.git|main|fea6afcf4a002c727e4509d6f55bd3e61d896151"
  "ab-download-manager|https://github.com/amir1376/ab-download-manager.git|master|f96b168721dd82ab1163df7d8f7ac219fe0e2200"
  "misterdownloadmanager|https://github.com/anefzaoui/misterdownloadmanager.git|main|3d4eef3f50f62c8e8cb2673f71d62ed2a83d846f"
  "miserdownloadmanager-naimbh|https://github.com/naimbh/misterdownloadmanager.git|main|1373c6b6265943eb8be1bf1959813a526e308dbd"
  "video-downloader|https://github.com/norjon17/video-downloader.git|main|74e7b61a25efb78b0a1ddc35ec692ebaccbca51d"
)

echo "Workspace: $ROOT"
for entry in "${REPOS[@]}"; do
  IFS='|' read -r dir url branch sha <<<"$entry"
  dest="$ROOT/$dir"
  if [ -d "$dest/.git" ]; then
    echo "== $dir: already present, fetching"
    git -C "$dest" fetch --quiet origin
  else
    echo "== $dir: cloning $url"
    git clone --quiet --branch "$branch" "$url" "$dest"
  fi
  if [ "$LATEST" = 1 ]; then
    git -C "$dest" checkout --quiet "$branch"
    git -C "$dest" pull --quiet --ff-only origin "$branch"
  else
    if git -C "$dest" cat-file -e "$sha^{commit}" 2>/dev/null; then
      git -C "$dest" -c advice.detachedHead=false checkout --quiet "$sha"
    else
      echo "   commit $sha not found (history rewritten?), staying on $branch"
    fi
  fi
  echo "   at $(git -C "$dest" rev-parse --short HEAD)"
done
echo "Done. Layout:"
ls -1 "$ROOT"
