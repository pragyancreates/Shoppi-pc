param([ValidateSet('auto','quick','unit','books','full','release')][string]$Suite = 'auto')
$ErrorActionPreference = 'Stop'
$branch = git branch --show-current
if (!$branch) { throw 'Check out a pushed branch first.' }
git fetch origin main $branch
if ($LASTEXITCODE) { throw 'Could not fetch CI refs.' }
$head = git rev-parse HEAD
$remote = git rev-parse "origin/$branch"
if ($LASTEXITCODE -or $head -ne $remote) { throw 'Push the intended revision before dispatch.' }
if ($Suite -eq 'auto') {
    $files = @(git diff --name-only --no-renames origin/main...HEAD)
    if ($LASTEXITCODE) { throw 'Could not determine changed paths.' }
    $Suite = 'full'
    if ($files.Count -and !($files -cnotmatch '^(src/(store/.*|store\.rs|books\.rs)|tests/books\.py)$')) {
        $Suite = 'quick'
    } elseif ($files.Count -and !($files -cnotmatch '^src/desktop\.rs$')) {
        $Suite = 'unit'
    }
}
Write-Host "Dispatching $Suite for $branch ($head)"
gh workflow run desktop.yml --ref $branch -f "suite=$Suite"
if ($LASTEXITCODE) { throw 'Desktop CI dispatch failed.' }
