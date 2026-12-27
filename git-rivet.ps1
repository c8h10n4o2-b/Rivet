# Use when the workspace host reserves the standard .git directory.
git --git-dir="$PSScriptRoot\.rivet-git" --work-tree="$PSScriptRoot" @args
exit $LASTEXITCODE
