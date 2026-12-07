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
    [switch]$RenamePrevious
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
    $partial="$destination.partial"
    if(Test-Path -LiteralPath $partial) { Remove-Item -LiteralPath $partial -Recurse -Force }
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
$distribution=Join-Path $PSScriptRoot 'skills\skill-finder\bin'
if(-not $ExecutablePath) {
    $ExecutablePath=Join-Path $release 'skill-finder.exe'
    if(-not(Test-Path -LiteralPath $ExecutablePath)) { $ExecutablePath=Join-Path $distribution 'skill-finder.exe' }
}
$ExecutablePath=AbsolutePath $ExecutablePath
if(-not(Test-Path -LiteralPath $ExecutablePath -PathType Leaf)) { throw "Cannot find executable $ExecutablePath. Build the active crate or supply -ExecutablePath." }
$runtimeNotices=@(@('onnxruntime-LICENSE.txt','onnxruntime-ThirdPartyNotices.txt') | Where-Object {
    Test-Path -LiteralPath (Join-Path $distribution $_) -PathType Leaf
})
$template=Join-Path $PSScriptRoot 'skills\skill-finder\SKILL.md'
if(-not(Test-Path -LiteralPath $template -PathType Leaf)) { throw "Bootstrap template $template is missing. Use a complete checkout." }
$application=Join-Path $SkillDirectory 'bin'
$previous=Join-Path $SkillDirectory 'scripts'
if(Test-Path -LiteralPath (Join-Path $previous 'skill-finder.exe') -PathType Leaf) {
    if(Test-Path -LiteralPath $application) {
        Write-Warning "The previous folder $previous and the folder $application both exist. The installer uses $application. Move any settings you need from the previous folder and delete it."
    } elseif((Get-Item -LiteralPath $previous -Force).LinkType) {
        Write-Warning "The previous folder $previous is a link, so the installer cannot rename it. Installing into $application."
    } else {
        $answer='y'
        if(-not $RenamePrevious) {
            if([Console]::IsInputRedirected) { $answer='n' }
            else { $answer=Read-Host "The executable sits in the previous folder $previous. Rename it to $application and keep its configuration and models? [Y/n]" }
        }
        if($answer -match '^\s*(y|yes)?\s*$') {
            try {
                Rename-Item -LiteralPath $previous -NewName 'bin' -ErrorAction Stop
                Write-Output "Renamed $previous to $application"
            } catch {
                Write-Warning "Cannot rename $previous ($($_.Exception.Message)). Close programs that use it, or rename it yourself. Installing into $application."
            }
        } else {
            Write-Output "Left $previous in place. Installing into $application."
        }
    }
}
$config=Join-Path $application 'skill-finder.toml'
$local=Join-Path $application 'skill-finder.local.toml'
if(-not(Test-Path -LiteralPath $SkillsRoot -PathType Container)) {
    throw "Cannot read skills root $SkillsRoot. Supply an existing directory."
}
if($ReplaceConfig -and (Test-Path -LiteralPath $local)) { throw "Local overlay $local would override replacement. Review or move it before -ReplaceConfig." }
$skillFile=Join-Path $SkillDirectory 'SKILL.md'
$skillLicense=Join-Path $SkillDirectory 'LICENSE'
$projectLicense=Join-Path $PSScriptRoot 'LICENSE'
foreach($path in @((Join-Path $application 'skill-finder.exe'),$config,$skillFile,$skillLicense)+@($runtimeNotices | ForEach-Object { Join-Path $application $_ })) { AssertPlainFile $path }
$script:Backup=Join-Path $InstallRoot ('backups\'+(Get-Date -Format 'yyyyMMddTHHmmssfffffff')+'-'+[guid]::NewGuid().ToString('N').Substring(0,8))
New-Item -ItemType Directory -Path $InstallRoot,$application -Force | Out-Null
InstallFile $ExecutablePath (Join-Path $application 'skill-finder.exe') 'skill-finder.exe'
foreach($name in $runtimeNotices) { InstallFile (Join-Path $distribution $name) (Join-Path $application $name) $name }
PlaceModels $distribution $application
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
Write-Output 'Run the installed build --summary, stats, and search commands to finish setup.'
