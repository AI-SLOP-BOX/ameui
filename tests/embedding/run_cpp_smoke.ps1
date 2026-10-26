$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$manifest = Join-Path $repo 'Cargo.toml'
$debug = Join-Path $repo 'target\debug'

cargo build --manifest-path $manifest --lib
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

$library = Join-Path $debug 'ame_ui.dll.lib'
if (-not (Test-Path $library)) {
    $library = Join-Path $debug 'ame_ui.lib'
}
if (-not (Test-Path $library)) { throw "Ame import library not found under $debug" }

$executable = Join-Path $debug 'ame_cpp_smoke.exe'
$source = Join-Path $repo 'tests\embedding\cpp_smoke.cpp'
$include = Join-Path $repo 'include'
& cl.exe /nologo /std:c++17 /EHsc "/I$include" $source /link "/LIBPATH:$debug" $library "/OUT:$executable"
if ($LASTEXITCODE -ne 0) { throw 'C++ compile/link failed' }
& $executable
if ($LASTEXITCODE -ne 0) { throw 'C++ embedding smoke failed' }
