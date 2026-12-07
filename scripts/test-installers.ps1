# Run from any directory with the standalone Windows release.
param([string]$ReleaseDirectory,[string]$ModelCacheDirectory)

$ErrorActionPreference='Stop'
$repo=Split-Path -Parent $PSScriptRoot
$fixture=Join-Path $repo ('temp\installer-test-'+[guid]::NewGuid().ToString('N'))
$install=Join-Path $fixture 'application with spaces'
$skill=Join-Path $install 'skills/skill-finder'
$application=Join-Path $skill 'scripts'
$library=Join-Path $fixture 'skills library'
$release=if($ReleaseDirectory) { (Resolve-Path -LiteralPath $ReleaseDirectory).Path } else { Join-Path $repo 'skills\skill-finder\scripts' }
New-Item -ItemType Directory -Path $library -Force | Out-Null
$installer=Join-Path $repo 'install.ps1'
$existingIndex=Join-Path $library 'skill-finder.index.sqlite'
[IO.File]::WriteAllText($existingIndex,'pre-existing index contents')
$indexBefore=(Get-FileHash -LiteralPath $existingIndex).Hash
$output=& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if(($output -join "`n") -notmatch 'build --summary.*stats.*search') { throw 'Placement did not show the initial build and verification commands.' }
foreach($name in @('skill-finder.exe','skill-finder.toml','onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt')) {
    if(-not(Test-Path -LiteralPath (Join-Path $application $name))) { throw "Missing installed file: $name" }
}
if (Get-ChildItem -LiteralPath $application -File -Filter '*.dll') {
    throw 'The Windows installer placed a runtime DLL alongside the executable.'
}
$bootstrap = Get-Content -LiteralPath (Join-Path $skill 'SKILL.md') -Raw
if((Get-FileHash -LiteralPath (Join-Path $skill 'LICENSE')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $repo 'LICENSE')).Hash) { throw 'Bootstrap license differs.' }
if(-not $bootstrap.Contains('scripts/skill-finder.exe')) { throw 'Bootstrap executable location was not set.' }
if((Get-FileHash -LiteralPath "$application\skill-finder.exe").Hash -ne (Get-FileHash -LiteralPath "$release\skill-finder.exe").Hash) { throw 'Executable hash differs.' }
& "$application\skill-finder.exe" --help | Out-Null
if($LASTEXITCODE -ne 0) { throw 'Installed help failed.' }
$config=Join-Path $application 'skill-finder.toml'
$custom=Get-Content -LiteralPath $config -Raw
$custom=$custom.Replace('max_results_default = 5','max_results_default = 3')
[IO.File]::WriteAllText($config,$custom,[Text.UTF8Encoding]::new($false))
$before=(Get-FileHash -LiteralPath $config).Hash
& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if((Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Repeat install overwrote custom configuration.' }
$backups=@(Get-ChildItem -LiteralPath "$install\backups" -Directory)
if($backups.Count -lt 1) { throw 'Repeat installation did not preserve prior files.' }
$selectedIndex=Join-Path $fixture 'selected index/skill-finder.index.sqlite'
& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -IndexPath $selectedIndex -ReplaceConfig
$replaced=Get-Content -LiteralPath $config -Raw
if(-not $replaced.Contains($selectedIndex.Replace('\','/')) -or -not $replaced.Contains('max_results_default = 5')) { throw 'Explicit configuration replacement failed.' }
$before=(Get-FileHash -LiteralPath $config).Hash
$local=Join-Path $application 'skill-finder.local.toml'
[IO.File]::WriteAllText($local,'[output]')
$rejected=$false
try { & $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -ReplaceConfig } catch { $rejected=$true }
if(-not $rejected -or (Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Local overlay replacement guard failed.' }
$missingExecutable=Join-Path $fixture 'missing.exe'
$invalid=Join-Path $fixture 'must not be created'
$rejected=$false
try { & $installer -InstallRoot $invalid -SkillsRoot $library -ExecutablePath $missingExecutable } catch { $rejected=$true }
if(-not $rejected -or (Test-Path -LiteralPath $invalid)) { throw 'Missing executable caused installation mutation.' }
if((Get-FileHash -LiteralPath $existingIndex).Hash -ne $indexBefore -or
   (Test-Path -LiteralPath "$existingIndex.state") -or
   (Test-Path -LiteralPath "$application\models") -or
   (Test-Path -LiteralPath "$library\models") -or
   (Test-Path -LiteralPath $selectedIndex)) { throw 'Placement modified index or model files.' }
if ($ModelCacheDirectory) {
    $indexDirectory = Split-Path -Parent $selectedIndex
    New-Item -ItemType Directory -Path $indexDirectory | Out-Null
    Copy-Item -LiteralPath (Resolve-Path -LiteralPath $ModelCacheDirectory).Path -Destination (Join-Path $indexDirectory 'models') -Recurse
    $sampleSkills = @{
        'concurrency-review' = 'Review Rust code for thread safety, data races, and locking problems.'
        'meeting-notes' = 'Summarize a meeting and record decisions and next steps.'
    }
    foreach ($name in $sampleSkills.Keys) {
        $sampleDirectory = New-Item -ItemType Directory -Path (Join-Path $library $name)
        @('---', "name: $name", "description: $($sampleSkills[$name])", '---') |
            Set-Content -LiteralPath (Join-Path $sampleDirectory.FullName 'SKILL.md')
    }
    $finder = Join-Path $application 'skill-finder.exe'
    & $finder build --summary
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $selectedIndex -PathType Leaf)) {
        throw 'Local build failed to publish the selected index.'
    }
    if (Test-Path -LiteralPath (Join-Path $application 'models')) {
        throw 'Local build created a model cache beside the executable.'
    }
    $json = '{"query":"check Rust for threads and data races"}' | & $finder search | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $json.error -or $json.results.Count -ne 2 -or $json.results[0].skill_name -ne 'concurrency-review') {
        throw 'Local semantic search failed with the standalone executable.'
    }
}
Write-Output "Windows installer checks passed. Fixtures: $fixture"
