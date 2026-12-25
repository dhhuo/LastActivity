# 本地构建脚本
# GNU 目标链（x86_64-pc-windows-gnu）需要完整的 mingw-w64 工具（dlltool / as / gcc），
# rustup 自带的那套只有 ld，会让 windows-sys / winreg 等 crate 构建失败。
# 这里自动定位 WinLibs 的 mingw64\bin 并前置到 PATH。
#
# 若本机没有 WinLibs，可先安装：
#   winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e

Set-Location -Path $PSScriptRoot

function Find-MingwBin {
    if ($env:MINGW_BIN -and (Test-Path "$env:MINGW_BIN\gcc.exe")) { return $env:MINGW_BIN }
    if ($env:MINGW_BIN -and (Test-Path "$env:MINGW_BIN\x86_64-w64-mingw32-gcc.exe")) { return $env:MINGW_BIN }

    $candidates = @()
    if ($env:LOCALAPPDATA) {
        $pkgRoot = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages"
        if (Test-Path $pkgRoot) {
            $candidates += Get-ChildItem -Path $pkgRoot -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue |
                ForEach-Object { Join-Path $_.FullName "mingw64\bin" }
        }
    }
    $candidates += "C:\mingw64\bin", "C:\msys64\mingw64\bin"

    foreach ($c in $candidates) {
        if (Test-Path (Join-Path $c "x86_64-w64-mingw32-gcc.exe")) { return $c }
    }
    return $null
}

$mingw = Find-MingwBin
if ($mingw) {
    $env:PATH = "$mingw;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = (Join-Path $mingw "x86_64-w64-mingw32-gcc.exe")
    Write-Host "[build] mingw-w64: $mingw"
} else {
    Write-Warning "[build] 未找到 mingw-w64（dlltool/as）。GNU 目标可能构建失败。"
    Write-Warning "[build] 安装方式：winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e"
    Write-Warning "[build] 或用 MINGW_BIN 环境变量指定 mingw64\bin 目录。"
}

& cargo @args
exit $LASTEXITCODE
