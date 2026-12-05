# Build a static CPU archive for the standalone Windows x64 release.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OnnxRuntimeSource,
    [Parameter(Mandatory)][string]$BuildRoot,
    [ValidateRange(1,64)][int]$Parallel = 8
)
$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $OnnxRuntimeSource).Path
$root = [IO.Path]::GetFullPath($BuildRoot)
$expectedCommit = '402979ac1bef89dcd55add41eaa7277c407599eb'
$commit = git -C $source rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $commit -ne $expectedCommit) {
    throw "Use the verified ONNX Runtime 1.31.0 source checkout at $expectedCommit."
}
$changes = git -C $source status --porcelain
if ($LASTEXITCODE -ne 0 -or $changes) {
    throw "The ONNX Runtime source checkout must be clean: $source"
}
$vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/vswhere.exe'
$libraryTool = & $vswhere -latest -products '*' -version '[17,18)' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\lib.exe' | Select-Object -First 1
if (-not $libraryTool) { throw 'Install the Visual Studio 2022 x64 C++ build tools.' }

New-Item -ItemType Directory -Path $root -Force | Out-Null
$probeSource = Join-Path $root 'link-probe.cc'
$probeProject = Join-Path $root 'link-probe.cmake'
$cpuinfoProject = Join-Path $root 'cpuinfo-x64.cmake'
Set-Content -LiteralPath $probeSource -Value @(
    'extern "C" const void* OrtGetApiBase();',
    'int main() { return OrtGetApiBase() == nullptr; }'
)
# Put the target on the actual CMake interface to resolve its transitive static libraries.
Set-Content -LiteralPath $probeProject -Value @(
    'add_executable(skill_finder_link_probe "${CMAKE_CURRENT_LIST_DIR}/link-probe.cc")',
    'target_link_libraries(skill_finder_link_probe PRIVATE onnxruntime)'
)
# cpuinfo otherwise omits its Windows x64 sources when the generator leaves this variable empty.
Set-Content -LiteralPath $cpuinfoProject -Value @(
    'if(NOT CMAKE_SYSTEM_PROCESSOR AND CMAKE_VS_PLATFORM_NAME STREQUAL "x64")',
    '  set(CMAKE_SYSTEM_PROCESSOR AMD64)',
    'endif()'
)
$build = Join-Path $root 'build'
& python (Join-Path $source 'tools/ci_build/build.py') --update --config Release --build_dir $build --parallel $Parallel --skip_tests --skip_submodule_sync --enable_msvc_static_runtime --cmake_generator 'Visual Studio 17 2022' --cmake_extra_defines 'onnxruntime_BUILD_UNIT_TESTS=OFF' "CMAKE_PROJECT_onnxruntime_INCLUDE=$probeProject" "CMAKE_PROJECT_cpuinfo_INCLUDE=$cpuinfoProject"
if ($LASTEXITCODE -ne 0) { throw 'ONNX Runtime CMake configuration failed.' }

$release = Join-Path $build 'Release'
& cmake --build $release --config Release --target skill_finder_link_probe --parallel $Parallel
if ($LASTEXITCODE -ne 0) { throw 'ONNX Runtime static link probe failed to build.' }
& (Join-Path $release 'Release/skill_finder_link_probe.exe')
if ($LASTEXITCODE -ne 0) { throw 'ONNX Runtime static link probe failed.' }

[xml]$project = Get-Content -LiteralPath (Join-Path $release 'skill_finder_link_probe.vcxproj') -Raw
$releaseGroup = $project.Project.ItemDefinitionGroup | Where-Object { $_.Condition -like "*=='Release|x64'" }
# The final executable already links SQLite with FTS5 and sqlite-vec support.
$relativeLibraries = $releaseGroup.Link.AdditionalDependencies -split ';' |
    Where-Object { $_ -match '[\\/]' -and (Split-Path -Leaf $_) -ne 'sqlite3_bundled.lib' } |
    Select-Object -Unique
$libraries = @($relativeLibraries | ForEach-Object { Join-Path $release $_ })
if (-not $libraries.Count -or $libraries.Where({ -not (Test-Path -LiteralPath $_ -PathType Leaf) -or $_ -like '*onnxruntime_providers_shared.lib' })) {
    throw 'The generated Release link probe did not resolve the static runtime libraries.'
}

$libraryRoot = Join-Path $root 'static-lib'
New-Item -ItemType Directory -Path $libraryRoot -Force | Out-Null
$archive = Join-Path $libraryRoot 'onnxruntime.lib'
$responseFile = Join-Path $root 'merge-libraries.rsp'
@("/OUT:""$archive""") + @($libraries | ForEach-Object { """$_""" }) |
    Set-Content -LiteralPath $responseFile -Encoding Unicode
& $libraryTool /nologo "@$responseFile"
if ($LASTEXITCODE -ne 0) { throw 'Cannot create the static ONNX Runtime archive.' }
Write-Output "Set ORT_LIB_PATH to $libraryRoot"
