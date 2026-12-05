# Run from any directory with a built Windows release and its matching runtime DLLs.
param([string]$ReleaseDirectory)

$ErrorActionPreference='Stop'
$repo=Split-Path -Parent $PSScriptRoot
$fixture=Join-Path $repo ('temp\installer-test-'+[guid]::NewGuid().ToString('N'))
$install=Join-Path $fixture 'application with spaces'
$skill=Join-Path $install 'skills/skill-finder'
$application=Join-Path $skill 'scripts'
$library=Join-Path $fixture 'skills library'
$release=if($ReleaseDirectory) { (Resolve-Path -LiteralPath $ReleaseDirectory).Path } else { Join-Path $repo 'src\skill-finder\target\release' }
New-Item -ItemType Directory -Path $library -Force | Out-Null
$installer=Join-Path $repo 'install.ps1'
& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RuntimeDirectory $release
foreach($name in @('skill-finder.exe','onnxruntime.dll','onnxruntime_providers_shared.dll','skill-finder.toml')) {
    if(-not(Test-Path -LiteralPath (Join-Path $application $name))) { throw "Missing installed file: $name" }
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
& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RuntimeDirectory $release
if((Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Repeat install overwrote custom configuration.' }
$backups=@(Get-ChildItem -LiteralPath "$install\backups" -Directory)
if($backups.Count -lt 1) { throw 'Upgrade did not preserve prior files.' }
$selectedIndex=Join-Path $fixture 'selected index.sqlite'
& $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RuntimeDirectory $release -IndexPath $selectedIndex -ReplaceConfig
$replaced=Get-Content -LiteralPath $config -Raw
if(-not $replaced.Contains($selectedIndex.Replace('\','/')) -or -not $replaced.Contains('max_results_default = 5')) { throw 'Explicit configuration replacement failed.' }
$before=(Get-FileHash -LiteralPath $config).Hash
$local=Join-Path $application 'skill-finder.local.toml'
[IO.File]::WriteAllText($local,'[output]')
$rejected=$false
try { & $installer -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RuntimeDirectory $release -ReplaceConfig } catch { $rejected=$true }
if(-not $rejected -or (Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Local overlay replacement guard failed.' }
$missingRuntime=Join-Path $fixture 'empty runtime'
New-Item -ItemType Directory -Path $missingRuntime -Force | Out-Null
$invalid=Join-Path $fixture 'must not be created'
$rejected=$false
try { & $installer -InstallRoot $invalid -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RuntimeDirectory $missingRuntime } catch { $rejected=$true }
if(-not $rejected -or (Test-Path -LiteralPath $invalid)) { throw 'Missing runtime caused installation mutation.' }
if((Test-Path -LiteralPath "$application\models") -or (Test-Path -LiteralPath "$library\skill-finder.index.sqlite")) { throw 'Placement acquired a model or created an index.' }
Write-Output "Windows installer checks passed. Fixtures: $fixture"
