<#
.SYNOPSIS
Place the Windows utility and bootstrap without indexing or acquiring models.
#>
[CmdletBinding()]
param(
    [string]$InstallRoot,
    [string]$SkillsRoot,
    [string]$IndexPath,
    [string]$ExecutablePath,
    [string]$RuntimeDirectory,
    [string]$SkillDirectory,
    [switch]$ReplaceConfig
)
$ErrorActionPreference='Stop'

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
if(-not(Test-Path -LiteralPath $SkillsRoot -PathType Container)) { throw "Cannot read skills root $SkillsRoot. Supply an existing directory." }
if(-not $IndexPath) { $IndexPath=Join-Path $SkillsRoot 'skill-finder.index.sqlite' }
$IndexPath=AbsolutePath $IndexPath
if(-not $SkillDirectory) { $SkillDirectory=Join-Path $InstallRoot 'skills\skill-finder' }
$SkillDirectory=AbsolutePath $SkillDirectory
$release=Join-Path $PSScriptRoot 'src\skill-finder\target\release'
if(-not $ExecutablePath) {
    $ExecutablePath=Join-Path $release 'skill-finder.exe'
    if(-not(Test-Path -LiteralPath $ExecutablePath)) { $ExecutablePath=Join-Path $PSScriptRoot 'skills\skill-finder\scripts\skill-finder.exe' }
}
$ExecutablePath=AbsolutePath $ExecutablePath
if(-not(Test-Path -LiteralPath $ExecutablePath -PathType Leaf)) { throw "Cannot find executable $ExecutablePath. Build the active crate or supply -ExecutablePath." }
if(-not $RuntimeDirectory) { $RuntimeDirectory=Split-Path -Parent $ExecutablePath }
$RuntimeDirectory=AbsolutePath $RuntimeDirectory
$dlls=@('onnxruntime.dll','onnxruntime_providers_shared.dll')
foreach($name in $dlls) {
    if(-not(Test-Path -LiteralPath (Join-Path $RuntimeDirectory $name) -PathType Leaf)) {
        throw "Required runtime file $name is missing from $RuntimeDirectory. Supply -RuntimeDirectory with the matching build runtime."
    }
}
$runtimeNotices=@(@('onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt') | Where-Object {
    Test-Path -LiteralPath (Join-Path $RuntimeDirectory $_) -PathType Leaf
})
$template=Join-Path $PSScriptRoot 'skills\skill-finder\SKILL.md'
if(-not(Test-Path -LiteralPath $template -PathType Leaf)) { throw "Bootstrap template $template is missing. Use a complete checkout." }
$application=Join-Path $SkillDirectory 'scripts'
$config=Join-Path $application 'skill-finder.toml'
$local=Join-Path $application 'skill-finder.local.toml'
if($ReplaceConfig -and (Test-Path -LiteralPath $local)) { throw "Local overlay $local would override replacement. Review or move it before -ReplaceConfig." }
$skillFile=Join-Path $SkillDirectory 'SKILL.md'
$skillLicense=Join-Path $SkillDirectory 'LICENSE'
$projectLicense=Join-Path $PSScriptRoot 'LICENSE'
foreach($path in @((Join-Path $application 'skill-finder.exe'),$config,$skillFile,$skillLicense)+@(($dlls + $runtimeNotices) | ForEach-Object { Join-Path $application $_ })) { AssertPlainFile $path }
$script:Backup=Join-Path $InstallRoot ('backups\'+(Get-Date -Format 'yyyyMMddTHHmmssfffffff')+'-'+[guid]::NewGuid().ToString('N').Substring(0,8))
New-Item -ItemType Directory -Path $InstallRoot,$application -Force | Out-Null
InstallFile $ExecutablePath (Join-Path $application 'skill-finder.exe') 'skill-finder.exe'
foreach($name in ($dlls + $runtimeNotices)) { InstallFile (Join-Path $RuntimeDirectory $name) (Join-Path $application $name) $name }
if($ReplaceConfig -or -not(Test-Path -LiteralPath $config)) {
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
    [IO.File]::WriteAllText($config,$text,[Text.UTF8Encoding]::new($false))
} else { Write-Output "Preserved configuration: $config" }
InstallFile $template $skillFile 'bootstrap-SKILL.md'
InstallFile $projectLicense $skillLicense 'bootstrap-LICENSE'
$installedExecutable = Join-Path $application 'skill-finder.exe'
Write-Output "Installed executable: $installedExecutable"
Write-Output "Bootstrap: $skillFile (register this directory with your agent)"
if(Test-Path -LiteralPath $script:Backup) { Write-Output "Replaced files backed up at: $script:Backup" }
Write-Output 'No index or model data was changed. Run the installed build --summary, stats, and search commands to finish setup.'
