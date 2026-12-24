<#
.SYNOPSIS
Place the Windows utility and bootstrap files.
#>
[CmdletBinding()]
param(
    [string]$InstallRoot,
    [string]$SkillsRoot,
    [string]$IndexPath,
    [string]$ExecutablePath,
    [string]$SkillDirectory,
    [switch]$ReplaceConfig,
    [Alias('-help')][switch]$Help,
    [ValidateSet('native','exe','python','both')][string]$Runtime,
    [switch]$NonInteractive,
    [switch]$UpdateConfig,
    [switch]$MigrateConfig,
    [switch]$RenamePrevious
)
$ErrorActionPreference='Stop'

if($Help -or $InstallRoot -eq '--help') {
    Write-Output @"
install.ps1 -InstallRoot PATH -SkillsRoot PATH [-SkillDirectory PATH]
  [-Runtime exe|python|both] Ask on Windows, default EXE when redirected.
  [-IndexPath PATH] [-ExecutablePath PATH] Override index or native source.
  [-MigrateConfig] Move native TOML and its overlay beside SKILL.md.
  [-UpdateConfig] Add missing settings without replacing existing values.
  [-ReplaceConfig] Back up and replace settings unless an overlay exists.
  [-RenamePrevious] Move legacy native files out of scripts.
  [-NonInteractive] Skip prompts. Preserve settings unless opted in.
"@
    return
}
function AbsolutePath([string]$Value) {
    if([string]::IsNullOrWhiteSpace($Value)) { throw 'A required path is empty. Supply -InstallRoot and -SkillsRoot.' }
    return [IO.Path]::GetFullPath($Value)
}
function AssertPlainFile([string]$Path) {
    if((Test-Path -LiteralPath $Path) -and -not(Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Destination $Path is not a regular file. Choose a file path before retrying."
    }
    if((Test-Path -LiteralPath $Path) -and (Get-Item -LiteralPath $Path -Force).LinkType) {
        throw "Destination $Path is a link. Choose a regular installation file."
    }
}
function PreserveFile([string]$Path,[string]$Name) {
    AssertPlainFile $Path
    if(-not(Test-Path -LiteralPath $Path)) { return }
    New-Item -ItemType Directory -Path $script:Backup -Force | Out-Null
    Copy-Item -LiteralPath $Path -Destination (Join-Path $script:Backup $Name)
}
# The model folder has the sanitised model name. A folder with this name is complete, because
# the application renames its download into place only after every file is written.
$modelFolderName='jinaai_jina-embeddings-v5-text-nano-retrieval'
function PlaceModels([string]$Distribution,[string]$Application) {
    $source=Join-Path (Join-Path $Distribution 'models') $modelFolderName
    if(-not(Test-Path -LiteralPath $source -PathType Container)) { return }
    $destination=Join-Path (Join-Path $Application 'models') $modelFolderName
    if(Test-Path -LiteralPath $destination) { Write-Output "Kept existing model folder: $destination"; return }
    if([IO.Path]::GetFullPath($source) -ieq [IO.Path]::GetFullPath($destination)) { return }
    # Copy beside the final name and rename at the end, so an interrupted copy is never taken for a complete folder.
    $partial="$destination.partial-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force | Out-Null
    Copy-Item -LiteralPath $source -Destination $partial -Recurse
    Rename-Item -LiteralPath $partial -NewName $modelFolderName
    Write-Output "Placed model folder: $destination"
}
function InstallFile([string]$Source,[string]$Destination,[string]$BackupName) {
    if([IO.Path]::GetFullPath($Source) -ieq [IO.Path]::GetFullPath($Destination)) { return }
    PreserveFile $Destination $BackupName
    Copy-Item -LiteralPath $Source -Destination $Destination -Force
    if((Get-FileHash -LiteralPath $Source).Hash -ne (Get-FileHash -LiteralPath $Destination).Hash) {
        throw "Installed file verification failed for $Destination. Restore its backup and retry."
    }
}

if([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'Use install.sh with a native Linux/macOS build.' }
$InstallRoot=AbsolutePath $InstallRoot
$SkillsRoot=AbsolutePath $SkillsRoot
if(-not $IndexPath) { $IndexPath=Join-Path $SkillsRoot 'skill-finder.index.sqlite' }
$IndexPath=AbsolutePath $IndexPath
if(-not $SkillDirectory) { $SkillDirectory=Join-Path $InstallRoot 'skills\skill-finder' }
$SkillDirectory=AbsolutePath $SkillDirectory
$release=Join-Path $PSScriptRoot 'src\skill-finder\target\x86_64-pc-windows-msvc\release'
$distribution=Join-Path $PSScriptRoot 'skills\skill-finder'
$promptAllowed=-not ($NonInteractive -or [Console]::IsInputRedirected)
function ConfirmChange([string]$Question) {
    return $promptAllowed -and ((Read-Host "$Question [y/N]") -match '^\s*(y|yes)\s*$')
}
if(-not $Runtime) {
    $Runtime='native'
    if($promptAllowed) {
        $answer=Read-Host 'Install Windows EXE, Python or both? [exe/python/both, default exe]'
        if($answer.Trim()) { $Runtime=$answer.Trim() }
    }
}
$native=$Runtime -ne 'python'
$python=$Runtime -in 'both','python'
if($native) {
    if(-not $ExecutablePath) {
        $ExecutablePath=Join-Path $release 'skill-finder.exe'
        if(-not(Test-Path -LiteralPath $ExecutablePath)) { $ExecutablePath=Join-Path $distribution 'bin\skill-finder.exe' }
    }
    $ExecutablePath=AbsolutePath $ExecutablePath
    if(-not(Test-Path -LiteralPath $ExecutablePath -PathType Leaf)) { throw "Cannot find executable $ExecutablePath. Supply -ExecutablePath." }
}
$files=@('SKILL.md')
if($native) { $files+=@('onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt') }
if($python) {
    $files+=@('scripts\skill-finder.py','scripts\requirements.txt')
    $files+=@(Get-ChildItem "$distribution\scripts" -File -Filter '*.py' | Where-Object Name -ne 'skill-finder.py' | ForEach-Object { "scripts\$($_.Name)" })
}
if(Test-Path "$distribution\locales\skill-finder.en.ftl") { $files+='locales\skill-finder.en.ftl' }
$files+=@('README.md','LICENSE')
function SourcePath([string]$Name) {
    if($Name -in 'README.md','LICENSE') { return Join-Path $PSScriptRoot $Name }
    return Join-Path $distribution $Name
}
foreach($name in $files) {
    if(-not(Test-Path -LiteralPath (SourcePath $name) -PathType Leaf)) { throw "Missing $name. Use a complete checkout." }
    AssertPlainFile (Join-Path $SkillDirectory $name)
}
if(-not(Test-Path -LiteralPath $SkillsRoot -PathType Container)) { throw "Cannot read skills root $SkillsRoot. Supply an existing directory." }
$application=Join-Path $SkillDirectory 'bin'
$previous=Join-Path $SkillDirectory 'scripts'
$config=Join-Path $SkillDirectory 'skill-finder.toml'
$local=Join-Path $SkillDirectory 'skill-finder.local.toml'
$private=Join-Path $application 'skill-finder.toml'
$privateLocal=Join-Path $application 'skill-finder.local.toml'
foreach($dir in $application,$previous,"$SkillDirectory\locales") {
    if((Test-Path -LiteralPath $dir) -and (Get-Item -LiteralPath $dir -Force).LinkType) { throw "Linked destination $dir. Choose a regular folder." }
}
foreach($path in $config,$local,$private,$privateLocal,"$application\skill-finder.exe") { AssertPlainFile $path }
if($ReplaceConfig) {
    foreach($path in $local,$privateLocal,"$previous\skill-finder.local.toml") {
        if(Test-Path -LiteralPath $path) { throw "Local overlay $path would override replacement. Review or move it before -ReplaceConfig." }
    }
    if($MigrateConfig) { throw 'Choose replacement or migration separately.' }
}
$script:Backup=Join-Path $InstallRoot ('backups\'+(Get-Date -Format 'yyyyMMddTHHmmssfffffff')+'-'+[guid]::NewGuid().ToString('N').Substring(0,8))
# Move only recognised legacy files. A scripts folder can already contain Python.
if($native -and (Test-Path "$previous\skill-finder.exe") -and -not(Test-Path $application)) {
    if($RenamePrevious -or (ConfirmChange "Move native files from $previous to ${application}?")) {
        New-Item -ItemType Directory -Path $application | Out-Null
        foreach($name in 'skill-finder.exe','skill-finder.toml','skill-finder.local.toml') {
            $path=Join-Path $previous $name
            AssertPlainFile $path
            if(Test-Path -LiteralPath $path) { Move-Item -LiteralPath $path -Destination $application }
        }
        if(-not(Get-ChildItem -LiteralPath $previous -Force)) { [IO.Directory]::Delete($previous) }
    }
}
# Native-only hosts need no Python. Refuse ambiguous syntax before any rewrite.
function ConvertSettings([string]$Text,[bool]$Rebase,[bool]$Fill) {
    $keys=[ordered]@{skills='root','discovery_depth','exclude_paths','include_dirs';index=@('path');model=@('location');log='path','name';output='max_results_default','language'}
    $lines=[Collections.Generic.List[string]]::new()
    $section=''
    $seen=@{}
    $indexNumber=0
    foreach($line in ($Text -split '\r?\n')) {
        $result=$line
        if($line -cmatch '^\s*\[\[\s*index\s*\]\]\s*(#.*)?$') {
            if($seen.ContainsKey('index')) { throw 'Cannot mix [index] and [[index]]. Review your configuration.' }
            $indexNumber++
            $section="index#$indexNumber"
            $keys.Remove('index')
        } elseif($line -match '^\s*\[([\w.-]+)\]\s*(#.*)?$') {
            $section=$Matches[1]
            if($indexNumber -and $section -eq 'index') { throw 'Cannot mix [index] and [[index]]. Review your configuration.' }
            if($seen.ContainsKey($section)) { throw "Duplicate section $section. Review $config manually." }
            $seen[$section]=$lines.Count
        } elseif($line -match '^\s*([\w-]+)\s*=\s*(.*)$') {
            $key=$Matches[1]
            $value=$Matches[2]
            $field="$section.$key"
            if($seen.ContainsKey($field) -or $value -match '"""|\x27{3}') { throw "Review $field manually before migration." }
            if($value.StartsWith('[') -and $value -notmatch '\]\s*(#.*)?$') {
                throw "Review $field. Use a single-line array for native migration."
            }
            $seen[$field]=$true
            $isPath=$field -in 'index.path','model.location','log.path' -or $field -match '^index#\d+\.path$'
            if($Rebase -and $isPath -and $value -notmatch '^(#|$)') {
                if($value -notmatch '^(["''])(.*?)\1\s*(#.*)?$') { throw "Cannot preserve $field. Use a quoted path." }
                $path=$Matches[2]
                $expanded=[Environment]::ExpandEnvironmentVariables($path)
                if($expanded -match '%[^%]+%') { throw "Resolve environment variables for $field before moving settings." }
                if($path -and -not [IO.Path]::IsPathRooted($expanded)) {
                    $result=$line.Insert($line.IndexOf($Matches[1])+1,'bin/')
                }
            }
        } elseif($line -notmatch '^\s*(#|$)') { throw "Review complex TOML manually before updating $config." }
        $lines.Add($result)
    }
    if($Fill) {
        foreach($section in $keys.Keys) {
            $missing=@($keys[$section] | Where-Object { -not $seen.ContainsKey("$section.$_") })
            if(-not $missing) { continue }
            if($seen.ContainsKey($section)) {
                $at=$lines.FindIndex([Predicate[string]]{param($item) $item -match "^\s*\[$section\]"})
            } else { $at=$lines.Count; $lines.Add("[$section]") }
            foreach($key in $missing) { $at++; $lines.Insert($at,"$key =  # Use default") }
        }
    }
    return $lines -join [Environment]::NewLine
}
function SaveSettings([string]$Path,[string]$Text,[bool]$Replace) {
    $temp="$Path.$([guid]::NewGuid()).tmp"
    try {
        [IO.File]::WriteAllText($temp,$Text,[Text.UTF8Encoding]::new($false))
        if($Replace) { [IO.File]::Replace($temp,$Path,"$temp.bak"); [IO.File]::Delete("$temp.bak") }
        else { [IO.File]::Move($temp,$Path) }
    } finally { [IO.File]::Delete($temp) }
}
function InvokeConfigUpgrade([string]$Action) {
    $tool=Join-Path $PSScriptRoot 'scripts\update_config.py'
    & python -B $tool $Action $SkillDirectory
    if($LASTEXITCODE -ne 0) { throw "Cannot upgrade settings at $SkillDirectory. Review TOML and retry with Python 3.12 or later." }
}
$pending=(Test-Path -LiteralPath $private) -and -not(Test-Path -LiteralPath $config)
if($pending -and -not $ReplaceConfig -and ($MigrateConfig -or (ConfirmChange "Move $private and its overlay beside SKILL.md at $SkillDirectory for both runtimes?"))) {
    if(Test-Path -LiteralPath $local) { throw "Move $local aside before migration." }
    $pair=[ordered]@{}
    if(Test-Path $privateLocal) { $pair[$privateLocal]=$local }
    $pair[$private]=$config
    foreach($path in $pair.Keys) { PreserveFile $path ("native-"+(Split-Path $path -Leaf)) }
    if($python) {
        InvokeConfigUpgrade 'move'
    } else {
        $prepared=@{}
        foreach($path in $pair.Keys) {
            $prepared[$path]=ConvertSettings ([IO.File]::ReadAllText($path)) $true $false
        }
        $made=@()
        try {
            foreach($path in $pair.Keys) {
                SaveSettings $pair[$path] $prepared[$path] $false
                $made+=$pair[$path]
                if([IO.File]::ReadAllText($pair[$path]) -cne $prepared[$path]) { throw "Verification failed for $path." }
            }
        } catch { foreach($path in $made) { [IO.File]::Delete($path) }; throw }
        foreach($path in $pair.Keys) { [IO.File]::Delete($path) }
    }
    $pending=$false
}
New-Item -ItemType Directory -Path $InstallRoot,$SkillDirectory -Force | Out-Null
if($native) {
    New-Item -ItemType Directory -Path $application -Force | Out-Null
    InstallFile $ExecutablePath "$application\skill-finder.exe" 'skill-finder.exe'
    Write-Output "Installed executable: $application\skill-finder.exe"
}
foreach($name in $files) {
    $target=Join-Path $SkillDirectory $name
    New-Item -ItemType Directory -Path (Split-Path $target) -Force | Out-Null
    InstallFile (SourcePath $name) $target (Split-Path $target -Leaf)
}
if($python) { Write-Output "From $SkillDirectory run python -m pip install -r scripts/requirements.txt then python scripts/skill-finder.py --help" }
# Retain configured cache paths. Relocate only the old default layout.
$legacyModels=Join-Path $application 'models'
$sharedModels=Join-Path $SkillDirectory 'models'
$hasCustomCache=$false
foreach($path in $config,$local,$private,$privateLocal) {
    if((Test-Path -LiteralPath $path) -and (Select-String -LiteralPath $path -Pattern '^\s*(model\.)?location\s*=\s*[^ #\t]' -Quiet)) {
        $hasCustomCache=$true
    }
}
if((Test-Path "$legacyModels\$modelFolderName") -and -not $hasCustomCache -and -not(Test-Path $sharedModels)) {
    Move-Item -LiteralPath $legacyModels -Destination $sharedModels
}
foreach($source in $application,$previous,$distribution) { PlaceModels $source $SkillDirectory }
foreach($name in 'onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt','README.md') {
    $old=Join-Path $application $name
    if(Test-Path -LiteralPath $old -PathType Leaf) {
        AssertPlainFile $old
        New-Item -ItemType Directory -Path $script:Backup -Force | Out-Null
        Move-Item -LiteralPath $old -Destination (Join-Path $script:Backup "legacy-$name")
    }
}
if($ReplaceConfig -or (-not $pending -and -not(Test-Path -LiteralPath $config))) {
    PreserveFile $config 'skill-finder.toml'
    $rootToml=ConvertTo-Json -InputObject ($SkillsRoot.Replace('\','/')) -Compress
    $indexToml=ConvertTo-Json -InputObject ($IndexPath.Replace('\','/')) -Compress
    $text=@"
[skills]
root = $rootToml
discovery_depth = 0

[index]
path = $indexToml

[output]
max_results_default = 5
"@
    SaveSettings $config (ConvertSettings $text $false $true) (Test-Path $config)
} elseif($pending) {
    Write-Output "Kept native-only configuration $private. Use -MigrateConfig to share it."
} elseif($UpdateConfig -or (ConfirmChange "Add missing options with default values to ${config}?")) {
    PreserveFile $config 'skill-finder.toml'
    if($python) {
        InvokeConfigUpgrade 'update'
    } else {
        $original=[IO.File]::ReadAllText($config)
        $updated=ConvertSettings $original $false $true
        if($original -cne $updated) { SaveSettings $config $updated $true }
    }
} else { Write-Output "Preserved configuration: $config" }
Write-Output "Bootstrap: $SkillDirectory\SKILL.md (register this directory with your agent)"
if(Test-Path -LiteralPath $script:Backup) { Write-Output "Replaced files backed up at: $script:Backup" }
Write-Output 'Run the installed build --summary, stats, and search commands to finish setup.'
