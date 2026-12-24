# Build the standalone Windows x64 executable with a static CPU runtime.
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
$savedFlags = $env:RUSTFLAGS
$savedTarget = $env:CARGO_BUILD_TARGET
$savedDynamicLink = $env:ORT_PREFER_DYNAMIC_LINK
$buildExit = 1
Push-Location $PSScriptRoot
try {
    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
        if (-not $env:ORT_LIB_PATH -or -not (Test-Path -LiteralPath $env:ORT_LIB_PATH -PathType Container)) {
            throw 'Set ORT_LIB_PATH to the absolute path of the static ONNX Runtime x64 build. See INSTALL.md.'
        }
        $env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-msvc'
        # Import the Windows system libraries used by the static ONNX archive.
        $env:RUSTFLAGS = "$savedFlags -l iphlpapi -l winhttp -l user32 -C target-feature=+crt-static".Trim()
        if ($CargoArguments -contains '--release') {
            # Rust panic locations otherwise expose the build user's registry path.
            $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
            if ($cargoHome -notmatch '\s') {
                $env:RUSTFLAGS += " --remap-path-prefix=$cargoHome=/cargo"
            }
        }
        $env:ORT_PREFER_DYNAMIC_LINK = '0'
        & cargo '+stable-x86_64-pc-windows-msvc' @CargoArguments
    } else {
        & cargo @CargoArguments
    }
    $buildExit = $LASTEXITCODE
}
finally {
    $env:RUSTFLAGS = $savedFlags
    $env:CARGO_BUILD_TARGET = $savedTarget
    $env:ORT_PREFER_DYNAMIC_LINK = $savedDynamicLink
    Pop-Location
}
exit $buildExit
