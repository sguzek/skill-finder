# Run from any directory with the standalone Windows release.
param([string]$ReleaseDirectory,[string]$ModelCacheDirectory)

$ErrorActionPreference='Stop'
$repo=Split-Path -Parent $PSScriptRoot
$fixture=Join-Path $repo ('temp\installer-test-'+[guid]::NewGuid().ToString('N'))
$install=Join-Path $fixture 'application with spaces'
$skill=Join-Path $install 'skills/skill-finder'
$application=Join-Path $skill 'bin'
$library=Join-Path $fixture 'skills library'
$release=if($ReleaseDirectory) { (Resolve-Path -LiteralPath $ReleaseDirectory).Path } else { Join-Path $repo 'skills\skill-finder\bin' }
New-Item -ItemType Directory -Path $library -Force | Out-Null
# The installer reads its distribution (notices, bootstrap, shipped models) from the folder that
# holds the script. Each scenario runs a copy of the installer in its own small repository
# fixture, so the checks do not depend on a models folder in the real working tree.
$modelFolderName='jinaai_jina-embeddings-v5-text-nano-retrieval'
function NewRepoCopy([string]$Name,[bool]$WithModel) {
    $copy=Join-Path $fixture $Name
    $bin=Join-Path $copy 'skills\skill-finder\bin'
    New-Item -ItemType Directory -Path $bin -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $repo 'install.ps1'),(Join-Path $repo 'LICENSE'),(Join-Path $repo 'README.md') -Destination $copy
    Copy-Item -LiteralPath (Join-Path $repo 'skills\skill-finder\SKILL.md') -Destination (Join-Path $copy 'skills\skill-finder')
    $scripts=New-Item -ItemType Directory -Path "$copy\skills\skill-finder\scripts"
    foreach($file in 'skill-finder.py','module.py','requirements.txt') {
        Set-Content -LiteralPath "$scripts\$file" -Value '# fixture'
    }
    New-Item -ItemType Directory "$copy\scripts" | Out-Null
    Copy-Item "$repo\scripts\update_config.py" "$copy\scripts"
    Copy-Item "$repo\skills\skill-finder\scripts\config_move.py" $scripts.FullName
    foreach($notice in @('onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt')) {
        Copy-Item -LiteralPath (Join-Path $repo "skills\skill-finder\$notice") -Destination (Split-Path $bin)
    }
    if($WithModel) {
        $model=Join-Path (Split-Path $bin) "models\$modelFolderName"
        New-Item -ItemType Directory -Path (Join-Path $model 'onnx') -Force | Out-Null
        [IO.File]::WriteAllText((Join-Path $model 'onnx\model.onnx'),'fake model weights')
        [IO.File]::WriteAllText((Join-Path $model 'tokenizer.json'),'fake tokenizer')
    }
    return $copy
}
$installer=Join-Path (NewRepoCopy 'repo-without-model' $false) 'install.ps1'
$usage=(& $installer --help) -join ' '
foreach($option in '-Runtime','-MigrateConfig','-UpdateConfig') {
    if(-not $usage.Contains($option)) { throw "Missing installer help for $option" }
}
$existingIndex=Join-Path $library 'skill-finder.index.sqlite'
[IO.File]::WriteAllText($existingIndex,'pre-existing index contents')
$indexBefore=(Get-FileHash -LiteralPath $existingIndex).Hash
$output=& $installer -Runtime native -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if(($output -join "`n") -notmatch 'build --summary.*stats.*search') { throw 'Placement did not show the initial build and verification commands.' }
foreach($name in @('skill-finder.toml','onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt')) {
    if(-not(Test-Path -LiteralPath (Join-Path $skill $name))) { throw "Missing installed file: $name" }
}
if (Get-ChildItem -LiteralPath $application -File -Filter '*.dll') {
    throw 'The Windows installer placed a runtime DLL alongside the executable.'
}
if((Get-FileHash -LiteralPath (Join-Path $skill 'README.md')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $repo 'README.md')).Hash) { throw 'Installed README differs.' }
$bootstrap = Get-Content -LiteralPath (Join-Path $skill 'SKILL.md') -Raw
if((Get-FileHash -LiteralPath (Join-Path $skill 'LICENSE')).Hash -ne (Get-FileHash -LiteralPath (Join-Path $repo 'LICENSE')).Hash) { throw 'Bootstrap license differs.' }
if(-not $bootstrap.Contains('bin/skill-finder.exe')) { throw 'Bootstrap executable location was not set.' }
if((Get-FileHash -LiteralPath "$application\skill-finder.exe").Hash -ne (Get-FileHash -LiteralPath "$release\skill-finder.exe").Hash) { throw 'Executable hash differs.' }
& "$application\skill-finder.exe" --help | Out-Null
if($LASTEXITCODE -ne 0) { throw 'Installed help failed.' }
$config=Join-Path $skill 'skill-finder.toml'
$custom=Get-Content -LiteralPath $config -Raw
$custom=$custom.Replace('max_results_default = 5','max_results_default = 3')
[IO.File]::WriteAllText($config,$custom,[Text.UTF8Encoding]::new($false))
$before=(Get-FileHash -LiteralPath $config).Hash
& $installer -Runtime native -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if((Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Repeat install overwrote custom configuration.' }
$backups=@(Get-ChildItem -LiteralPath "$install\backups" -Directory)
if($backups.Count -lt 1) { throw 'Repeat installation did not preserve prior files.' }
$selectedIndex=Join-Path $fixture 'selected index/skill-finder.index.sqlite'
& $installer -Runtime native -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -IndexPath $selectedIndex -ReplaceConfig
$replaced=Get-Content -LiteralPath $config -Raw
if(-not $replaced.Contains($selectedIndex.Replace('\','/')) -or -not $replaced.Contains('max_results_default = 5')) { throw 'Explicit configuration replacement failed.' }
$before=(Get-FileHash -LiteralPath $config).Hash
$local=Join-Path $skill 'skill-finder.local.toml'
[IO.File]::WriteAllText($local,'[output]')
$rejected=$false
try { & $installer -Runtime native -InstallRoot $install -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -ReplaceConfig } catch { $rejected=$true }
if(-not $rejected -or (Get-FileHash -LiteralPath $config).Hash -ne $before) { throw 'Local overlay replacement guard failed.' }
# An earlier install keeps the executable in a scripts folder. Without a terminal the installer
# leaves that folder alone. With -RenamePrevious it renames the folder and keeps its settings.
foreach($caseName in @('keep','rename')) {
    $previousScripts=Join-Path $fixture "previous-$caseName\skills\skill-finder\scripts"
    New-Item -ItemType Directory -Path $previousScripts -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $release 'skill-finder.exe') -Destination $previousScripts
    [IO.File]::WriteAllText((Join-Path $previousScripts 'skill-finder.toml'),'# old settings')
}
$keepRoot=Join-Path $fixture 'previous-keep'
# A child process with piped input has redirected standard input, like a scripted install.
$null | & pwsh -NoProfile -File $installer -Runtime native -InstallRoot $keepRoot -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') | Out-Null
if($LASTEXITCODE -ne 0) { throw 'The noninteractive install failed.' }
if(-not (Test-Path -LiteralPath "$keepRoot\skills\skill-finder\scripts") -or -not (Test-Path -LiteralPath "$keepRoot\skills\skill-finder\bin\skill-finder.exe")) { throw 'A noninteractive install must leave the previous scripts folder and install into bin.' }
$renameRoot=Join-Path $fixture 'previous-rename'
& $installer -Runtime native -InstallRoot $renameRoot -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe') -RenamePrevious
if(Test-Path -LiteralPath "$renameRoot\skills\skill-finder\scripts") { throw 'The previous scripts folder was not renamed.' }
if(-not (Get-Content -LiteralPath "$renameRoot\skills\skill-finder\bin\skill-finder.toml" -Raw).Contains('# old settings')) { throw 'Renaming lost the previous settings.' }
$missingExecutable=Join-Path $fixture 'missing.exe'
$invalid=Join-Path $fixture 'must not be created'
$rejected=$false
try { & $installer -Runtime native -InstallRoot $invalid -SkillsRoot $library -ExecutablePath $missingExecutable } catch { $rejected=$true }
if(-not $rejected -or (Test-Path -LiteralPath $invalid)) { throw 'Missing executable caused installation mutation.' }
if((Get-FileHash -LiteralPath $existingIndex).Hash -ne $indexBefore -or
   (Test-Path -LiteralPath "$existingIndex.state") -or
   (Test-Path -LiteralPath "$skill\models") -or
   (Test-Path -LiteralPath "$library\models") -or
   (Test-Path -LiteralPath $selectedIndex)) { throw 'Placement modified index or model files.' }
# A distribution that ships a models folder: the first install copies it beside SKILL.md.
$shippedInstaller=Join-Path (NewRepoCopy 'repo-with-model' $true) 'install.ps1'
$shippedInstall=Join-Path $fixture 'shipped application'
$shippedApplication=Join-Path $shippedInstall 'skills\skill-finder'
$shippedOutput=& $shippedInstaller -Runtime native -InstallRoot $shippedInstall -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if(($shippedOutput -join "`n") -notmatch 'Placed model folder') { throw 'Placement did not report the copied model folder.' }
$placedModel=Join-Path $shippedApplication "models\$modelFolderName"
if((Get-Content -LiteralPath (Join-Path $placedModel 'onnx\model.onnx') -Raw) -ne 'fake model weights' -or
   (Get-Content -LiteralPath (Join-Path $placedModel 'tokenizer.json') -Raw) -ne 'fake tokenizer') { throw 'The shipped model folder was not copied completely.' }
if(Test-Path -LiteralPath "$placedModel.partial") { throw 'Placement left a partial model folder.' }
# A second placement keeps the existing complete model folder.
[IO.File]::WriteAllText((Join-Path $placedModel 'tokenizer.json'),'edited by the user')
$shippedOutput=& $shippedInstaller -Runtime native -InstallRoot $shippedInstall -SkillsRoot $library -ExecutablePath (Join-Path $release 'skill-finder.exe')
if(($shippedOutput -join "`n") -notmatch 'Kept existing model folder') { throw 'Repeat placement did not report the kept model folder.' }
if((Get-Content -LiteralPath (Join-Path $placedModel 'tokenizer.json') -Raw) -ne 'edited by the user') { throw 'Repeat placement replaced an existing model folder.' }
if ($ModelCacheDirectory) {
    Copy-Item -LiteralPath (Resolve-Path -LiteralPath $ModelCacheDirectory).Path -Destination (Join-Path $skill 'models') -Recurse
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
    $json = '{"query":"check Rust for threads and data races"}' | & $finder search | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0 -or $json.error -or $json.results.Count -ne 2 -or $json.results[0].skill_name -ne 'concurrency-review') {
        throw 'Local semantic search failed with the standalone executable.'
    }
}

# Python-only installation must work with no native release.
$pythonRoot=Join-Path $fixture 'python'
$package=Join-Path $pythonRoot 'skills/skill-finder'
& $installer -InstallRoot $pythonRoot -SkillsRoot $library -Runtime python
if(Test-Path "$package\bin") { throw 'Python created bin.' }
foreach($file in 'scripts/skill-finder.py','scripts/module.py','scripts/requirements.txt','skill-finder.toml') {
    if(-not(Test-Path "$package\$file")) { throw "Missing $file" }
}
# A mixed legacy folder keeps Python and preserves the native configuration origin.
Set-Content "$package\scripts\custom.py" '# user'
Copy-Item "$release\skill-finder.exe" "$package\scripts"
Set-Content "$package\scripts\skill-finder.toml" '# private'
& $installer -InstallRoot $pythonRoot -SkillsRoot $library -Runtime both -RenamePrevious -ExecutablePath "$release\skill-finder.exe"
if((Get-Content "$package\scripts\custom.py") -ne '# user' -or (Get-Content "$package\bin\skill-finder.toml") -ne '# private') { throw 'Mixed upgrade lost files.' }
foreach($dir in "$package\bin",$application) {
    if(Get-ChildItem $dir -Force | Where-Object Name -notin 'skill-finder.exe','skill-finder.toml','skill-finder.local.toml') { throw "Unexpected bin content in $dir" }
}
# Native-only configuration is never shadowed without explicit consent.
$target=Join-Path $fixture 'upgrade'
$shared=Join-Path $target 'skills/skill-finder'
New-Item -ItemType Directory "$shared\bin" -Force | Out-Null
Set-Content "$shared\bin\skill-finder.toml" -Value '[index]','path = "old.sqlite" # keep','[output]','language = "en"'
Set-Content "$shared\bin\skill-finder.local.toml" -Value '[log]','path = "logs"'
$argsUpgrade=@{InstallRoot=$target; SkillsRoot=$library; Runtime='python'}
& $installer @argsUpgrade -NonInteractive
if(Test-Path "$shared\skill-finder.toml") { throw 'An unattended upgrade masked native settings.' }
& $installer @argsUpgrade -MigrateConfig -UpdateConfig
$main=Get-Content "$shared\skill-finder.toml" -Raw
if($main -notmatch 'bin/old.sqlite.*# keep' -or $main -notmatch 'max_results_default\s*=' -or $main -notmatch 'language = "en"') { throw 'Upgrade changed an option or omitted a default.' }
if((Get-Content "$shared\skill-finder.local.toml" -Raw) -notmatch 'bin/logs' -or (Test-Path "$shared\bin\skill-finder.toml")) { throw 'Overlay migration lost its origin.' }
$hash=(Get-FileHash "$shared\skill-finder.toml").Hash
& $installer @argsUpgrade -UpdateConfig
if((Get-FileHash "$shared\skill-finder.toml").Hash -ne $hash) { throw 'Second update changed settings.' }
# Old installers kept the cache and notices under bin. Preserve bytes on upgrade.
$legacyRoot=Join-Path $fixture 'legacy-cache'
$skill=Join-Path $legacyRoot 'skills/skill-finder'
$application=Join-Path $skill 'bin'
$legacy="$application\models\$modelFolderName"
New-Item -ItemType Directory -Path $legacy -Force | Out-Null
Set-Content "$legacy\tokenizer.json" 'legacy model'
Set-Content "$application\onnxruntime-LICENSE.txt" 'legacy notice'
& $installer -Runtime native -NonInteractive -InstallRoot $legacyRoot -SkillsRoot $library -ExecutablePath "$release\skill-finder.exe"
if((Get-Content "$skill\models\$modelFolderName\tokenizer.json") -ne 'legacy model') { throw 'Legacy cache lost.' }
if(Test-Path "$application\onnxruntime-LICENSE.txt") { throw 'Old notice still under bin.' }
if(Test-Path "$application\models") {
    # A configured cache must never be discarded.
    throw 'Legacy cache still under bin.'
}
# A malformed value must not be promoted into the active shared file.
$badRoot=Join-Path $fixture 'bad-configuration'
$badPackage=Join-Path $badRoot 'skills/skill-finder'
New-Item -ItemType Directory "$badPackage\bin" -Force | Out-Null
$old="$badPackage\bin\skill-finder.toml"
Set-Content $old -Value '[skills]','root = ["incomplete"'
$rejected=$false
try { & $installer -Runtime python -InstallRoot $badRoot -SkillsRoot $library -MigrateConfig } catch { $rejected=$true }
if(-not $rejected -or -not(Test-Path $old) -or (Test-Path "$badPackage\skill-finder.toml")) { throw 'Malformed configuration was migrated.' }
# A valid multi-line root array survives missing-option updates.
Set-Content $old -Value '[skills]','root = [','  "D:/team",','  "D:/personal"',']'
& $installer -Runtime python -InstallRoot $badRoot -SkillsRoot $library -MigrateConfig -UpdateConfig
$settings=Get-Content "$badPackage\skill-finder.toml" -Raw
if($settings -notmatch 'D:/personal' -or $settings -notmatch 'exclude_paths =') { throw 'Root array upgrade failed.' }
# Updating repeated tables must never append an incompatible [index] table.
foreach ($mode in 'native','python') {
    $target=Join-Path $fixture "named-$mode"
    $package=Join-Path $target 'skills/skill-finder'
    New-Item -ItemType Directory "$package\bin" -Force | Out-Null
    Set-Content "$package\bin\skill-finder.toml" -Value '[[index]]','roots=["D:/a"]','path="a.db"','[[index]]','roots=["D:/b"]','path="b.db"'
    & $installer -Runtime $mode -InstallRoot $target -SkillsRoot $library -ExecutablePath "$release\skill-finder.exe" -MigrateConfig -UpdateConfig -NonInteractive
    $text=Get-Content "$package\skill-finder.toml" -Raw
    if ($text -match '(?m)^\[index\]' -or $text -notmatch 'bin/a.db' -or $text -notmatch 'bin/b.db' -or $text -notmatch 'exclude_paths =') {
        throw "Named configuration upgrade failed for $mode."
    }
}
Write-Output "Windows installer checks passed. Fixtures: $fixture"
