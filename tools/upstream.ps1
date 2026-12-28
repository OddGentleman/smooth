<#
.SYNOPSIS
  Brings a new official version of Smooth into this branch, with the assistant kept.
.DESCRIPTION
  Merges the newest release of fursonek/smooth (or the one asked for) into the branch you are on.
  Stops, and says how to go on, when both sides changed the same lines. Nothing leaves this PC without -Push.
.PARAMETER Version
  An official version such as 0.7.0. Left out: the newest.
.PARAMETER Build
  Test and build here afterwards. Needs Rust and the Visual Studio C++ build tools.
.PARAMETER Install
  Like -Build, and then put the program in the place of the installed one.
.PARAMETER Push
  Send the branch and a tag to your fork, where GitHub tests, builds and publishes the release.
.EXAMPLE
  .\tools\upstream.ps1 -Push
#>
[CmdletBinding()]
param([string]$Version, [switch]$Build, [switch]$Install, [switch]$Push)

$ErrorActionPreference = 'Stop'
$Official = 'https://github.com/fursonek/smooth'
$Branch = 'gemini-assistant'

function Fail([string]$text) {
    Write-Host $text -ForegroundColor Red
    exit 1
}
# A command that must work.
function Run([string]$what) {
    & $what @args
    if ($LASTEXITCODE -ne 0) { Fail "This did not work: $what $args" }
}

Set-Location (Split-Path $PSScriptRoot -Parent)
$now = git rev-parse --abbrev-ref HEAD
if ($now -ne $Branch) { Fail "You are on '$now'. First: git switch $Branch" }
if (Test-Path (git rev-parse --git-path MERGE_HEAD)) { Fail "A merge is not finished. Finish it with: git commit    or undo it with: git merge --abort" }
if (git status --porcelain --untracked-files=no) { Fail 'There are changes that are not committed. Commit them first, or put them aside with: git stash' }

# Official versions are kept apart from the tags of the fork, which have the same names.
if ((git remote) -notcontains 'upstream') { Run git remote add upstream $Official }
Run git config remote.upstream.tagOpt --no-tags
Run git fetch --quiet upstream '+refs/tags/v*:refs/upstream/v*'
$all = @(git for-each-ref --format='%(refname:lstrip=2)' refs/upstream | Where-Object { $_ -match '^v\d+\.\d+\.\d+$' } | Sort-Object { [version]$_.Substring(1) })
if (-not $all) { Fail 'No official versions found.' }
$tag = if ($Version) { 'v' + $Version.TrimStart('v') } else { $all[-1] }
if ($all -notcontains $tag) { Fail "There is no official version $tag. There are: $($all -join ', ')" }

git merge-base --is-ancestor "refs/upstream/$tag" HEAD
if ($LASTEXITCODE -eq 0) {
    Write-Host "Official $tag is already in this branch."
} else {
    Write-Host "Merging official $tag..."
    # Remember how a conflict was solved, so that it is not asked twice.
    Run git config rerere.enabled true
    git merge --no-ff -m "Merge official Smooth $tag" "refs/upstream/$tag"
    if ($LASTEXITCODE -ne 0) {
        Write-Host "`nBoth sides changed the same lines in:" -ForegroundColor Yellow
        git diff --name-only --diff-filter=U | ForEach-Object { Write-Host "  $_" }
        Fail "Solve them, then: git add -A; git commit    and run this again.`nOr go back to how it was: git merge --abort"
    }
}
$own = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value

if ($Build -or $Install) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail 'Rust is missing: https://rustup.rs. Or let GitHub build it: run this with -Push.' }
    Run cargo test --workspace --locked
    Run cargo build --release --locked -p smooth-shell
    $exe = Join-Path (Get-Location) 'target/release/smooth.exe'
    Write-Host "Built: $exe" -ForegroundColor Green
    if ($Install) {
        foreach ($do in '--quit', '--install') {
            # Without -Wait, which would also wait for the copy that is started at the end.
            $p = Start-Process $exe $do -PassThru
            $null = $p.Handle
            $p.WaitForExit()
            if ($p.ExitCode -ne 0) { Fail "This did not work: smooth.exe $do" }
        }
    }
}
if ($Push) {
    Run git push -u origin $Branch
    if (git ls-remote --tags origin "refs/tags/v$own") {
        Write-Host "The branch is on your fork. Version $own already has a tag there, so no new release is made."
    } else {
        Run git push origin "HEAD:refs/tags/v$own"
        $page = (git remote get-url origin) -replace '\.git$', ''
        Write-Host "GitHub now tests and builds $own. Watch: $page/actions" -ForegroundColor Green
    }
}
if (-not ($Build -or $Install -or $Push)) { Write-Host "Done: Smooth $own with the assistant. Next: -Push to let GitHub build it, or -Install to build it here." -ForegroundColor Green }
# Not the code of the last question to git.
exit 0
