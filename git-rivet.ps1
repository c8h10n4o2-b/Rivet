# SPDX-License-Identifier: MPL-2.0
# Use when the workspace host reserves the standard .git directory.
git --git-dir="$PSScriptRoot\.rivet-git" --work-tree="$PSScriptRoot" @args
exit $LASTEXITCODE
