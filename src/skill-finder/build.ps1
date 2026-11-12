# Uses the project-local portable GNU tools when present; changes only this process.
[string[]]$CargoArguments = if ($args.Count -gt 0) { @($args) } else { @('test') }
# PowerShell consumes its end-of-parameters marker before invoking a script.
if ($CargoArguments[0] -eq 'clippy' -and $CargoArguments -notcontains '--') {
    $forwarded = [System.Collections.Generic.List[string]]::new()
    $forwarded.AddRange([string[]]$CargoArguments)
    for ($argumentIndex = 1; $argumentIndex -lt $forwarded.Count; $argumentIndex++) {
        if ($forwarded[$argumentIndex] -match '^-[ADFW]') {
            $forwarded.Insert($argumentIndex, '--')
            break
        }
    }
    $CargoArguments = $forwarded.ToArray()
}

$ErrorActionPreference = 'Stop'
$savedPath = $env:PATH
$savedFlags = $env:RUSTFLAGS
$savedRuntime = $env:ORT_DYLIB_PATH
$toolBin = Join-Path $PSScriptRoot '../../temp/toolchain/w64devkit/bin'
$buildExit = 1
Push-Location $PSScriptRoot
try {
    if ($IsWindows -and (Test-Path -LiteralPath (Join-Path $toolBin 'gcc.exe'))) {
        $env:PATH = "$toolBin;$env:PATH"
        # Match Rust's bundled GNU unwinding libraries rather than the C compiler's ABI.
        $env:RUSTFLAGS = "$savedFlags -C link-self-contained=yes".Trim()
    }
    $nativeDirectory = Join-Path $PSScriptRoot 'native'
    $runtimePath = Join-Path $nativeDirectory 'onnxruntime.dll'
    if ($IsWindows -and (Test-Path -LiteralPath $runtimePath)) {
        $env:ORT_DYLIB_PATH = $runtimePath
    }
    & cargo @CargoArguments
    $buildExit = $LASTEXITCODE
    if ($buildExit -eq 0 -and $IsWindows -and (Test-Path -LiteralPath $runtimePath)) {
        foreach ($profile in @('debug', 'release')) {
            $outputDirectory = Join-Path $PSScriptRoot "target/$profile"
            if (Test-Path -LiteralPath $outputDirectory) {
                Copy-Item -LiteralPath $runtimePath -Destination $outputDirectory -Force
                Copy-Item -LiteralPath (Join-Path $nativeDirectory 'onnxruntime_providers_shared.dll') -Destination $outputDirectory -Force
            }
        }
    }
}
finally {
    $env:PATH = $savedPath
    $env:RUSTFLAGS = $savedFlags
    $env:ORT_DYLIB_PATH = $savedRuntime
    Pop-Location
}
exit $buildExit
