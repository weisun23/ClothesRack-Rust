param([switch]$Verify, [string]$SigningThumbprint, [string]$TimestampServer)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
$local = Join-Path $PSScriptRoot '.toolchain'
if (Test-Path -LiteralPath "$local/cargo/bin/rustc.exe") {
    $env:CARGO_HOME = Join-Path $local 'cargo'
    $env:RUSTUP_HOME = Join-Path $local 'rustup'
    $env:Path = "$local/cargo/bin;$env:Path"
}
# 项目可单独提供 LLVM dlltool。混用 GNU ld 和 LLVM 导入库时可能丢失部分 Windows API 项。
if (Test-Path -LiteralPath '.toolchain/dlltool/dlltool.exe') {
    $env:Path = "$((Resolve-Path -LiteralPath '.toolchain/dlltool').Path);$env:Path"
}
# Rust 的异常位置可能包含 Cargo 缓存和本机用户名。使用分隔符传参，兼容带空格的目录。
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
$flags = @('-C', 'target-feature=+crt-static')
if ((rustc -vV) -match 'host: x86_64-pc-windows-gnu' -and (Test-Path -LiteralPath '.toolchain/dlltool/dlltool.exe')) {
    $rustLld = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/rust-lld.exe'
    $linkers = (New-Item -ItemType Directory -Path "$local/cargo-lld" -Force).FullName
    Copy-Item -LiteralPath $rustLld -Destination "$linkers/ld.exe" -Force
    $flags += @('-C', "link-arg=-B$linkers/")
}
foreach ($entry in @(@($PSScriptRoot, '/source'), @($cargoHome, '/cargo'), @($rustupHome, '/rustup'))) {
    $prefix = [IO.Path]::GetFullPath($entry[0])
    $flags += "--remap-path-prefix=$prefix=$($entry[1])"
    $flags += "--remap-path-prefix=$($prefix.Replace('\','/'))=$($entry[1])"
}
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
cargo test --locked --bin ClothesRack
if ($LASTEXITCODE -ne 0) { throw 'Rust 测试未通过' }
cargo build --locked --release --bins
if ($LASTEXITCODE -ne 0) { throw '发布构建失败' }
New-Item -ItemType Directory -Path 'releases' -Force | Out-Null
$licenses = @([IO.File]::ReadAllText("$PSScriptRoot/NOTICE"), [IO.File]::ReadAllText("$PSScriptRoot/LICENSE"))
$metadata = cargo metadata --locked --filter-platform x86_64-pc-windows-gnu --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw '依赖元数据读取失败' }
# metadata 还列出当前未启用的可选算法。按实际 Windows 依赖树打包许可，并校验每个构建包都有对应元数据。
$built = @(cargo tree --locked --target x86_64-pc-windows-gnu --edges normal,build --prefix none --format '{p}')
if ($LASTEXITCODE -ne 0 -or !$built.Count) { throw '依赖列表读取失败' }
$built = @($built | ForEach-Object { ($_ -split ' ')[0,1] -join ' ' } | Sort-Object -Unique)
$known = @($metadata.packages | ForEach-Object { "$($_.name) v$($_.version)" })
if ($built | Where-Object { $known -notcontains $_ }) { throw '构建依赖缺少许可元数据' }
foreach ($package in $metadata.packages) {
    if (-not $package.source -or $built -notcontains "$($package.name) v$($package.version)") { continue }
    $folder = Split-Path -Parent $package.manifest_path
    $licenses += "$($package.name) $($package.version)   $($package.license)"
    # 同一仓库发布的子包可能不包含仓库根目录中的许可。只为已核实的版本使用原许可。
    if ($package.name -in @('jsonschema-graph','jsonschema-regex','jsonschema-value') -and $package.version -eq '0.67.0') {
        $parent = $metadata.packages | Where-Object { $_.name -eq 'jsonschema' -and $_.version -eq $package.version }
        $folder = Split-Path -Parent $parent.manifest_path
    }
    # similar 以及 CSV 的数字格式化依赖 ryu 随包使用 Apache 2.0，其他依赖仍逐项核对 MIT 许可。
    if ($package.name -in @('uuid-simd','vsimd') -and $package.version -eq '0.8.0' -and $package.license -eq 'MIT') {
        $files = @(Get-Item -LiteralPath "$PSScriptRoot/tools/LICENSE-simd.txt")
    } elseif ($package.name -eq 'bytecount' -and $package.license -match '\bMIT\b') {
        $files = @(Get-Item -LiteralPath "$folder/LICENSE.MIT")
    } elseif ($package.license -in @('BSD-2-Clause','BSD-3-Clause','Unicode-3.0')) {
        $files = @(Get-Item -LiteralPath "$folder/LICENSE")
        if ([IO.File]::ReadAllText($files[0].FullName) -notmatch 'Redistribution and use|UNICODE LICENSE V3'){throw "许可格式异常 $($package.name)"}
    } elseif ($package.name -in @('similar','ryu','constant_time_eq','zopfli','unicode-general-category') -and $package.license -match '\bApache-2\.0\b') {
        $filename = if ($package.name -in @('similar','unicode-general-category')) { 'LICENSE' } elseif ($package.name -eq 'zopfli') { 'COPYING' } else { 'LICENSE-APACHE' }
        $files = @(Get-Item -LiteralPath (Join-Path $folder $filename))
        $notice = [IO.File]::ReadAllText($files[0].FullName)
        if ($notice -notmatch 'Apache License\s+Version 2\.0' -or $notice -notmatch 'END OF TERMS AND CONDITIONS') { throw "需要复核 $($package.name) 许可" }
        if (Test-Path -LiteralPath (Join-Path $folder 'NOTICE')) { $files += Get-Item -LiteralPath (Join-Path $folder 'NOTICE') }
    } elseif ($package.name -in @('zlib-rs','foldhash','slotmap') -and $package.license -eq 'Zlib') {
        $files = @(Get-Item -LiteralPath (Join-Path $folder 'LICENSE'))
        if ([IO.File]::ReadAllText($files[0].FullName) -notmatch 'This notice may not be removed') { throw 'zlib-rs 许可不完整' }
    } elseif ($package.license -notmatch '\bMIT\b') {
        throw "需要复核第三方许可 $($package.name) $($package.license)"
    } elseif ($package.name -eq 'quircs') {
        # 此包的元数据标注 MIT，实际 LICENSE 保留了 quirc 的 ISC 许可声明，随包完整分发。
        $files = @(Get-Item -LiteralPath (Join-Path $folder 'LICENSE'))
        $notice = [IO.File]::ReadAllText($files[0].FullName)
        if ($notice -notmatch 'Daniel Beer' -or $notice -notmatch 'Friedel Ziegelmayer' -or $notice -notmatch 'Permission to use, copy, modify') {
            throw 'quircs 许可声明发生变化，需要复核'
        }
    } else {
        $files = @(Get-ChildItem -LiteralPath $folder -File | Where-Object { $_.Name -match '^license[-_](mit|unicode|whatwg)(\.(txt|md))?$' })
        if (!($files.Name -match '^LICENSE[-_]MIT(\.(txt|md))?$')) {
            $files = @(Get-ChildItem -LiteralPath $folder -File | Where-Object { $_.Name -match '^LICENSE(\.(txt|md))?$' })
            if ($files.Count -ne 1 -or [IO.File]::ReadAllText($files[0].FullName) -notmatch 'Permission is hereby granted') { throw "缺少 $($package.name) 的 MIT 许可文件" }
        }
        if ($package.name -in @('encoding_rs','chardetng')) { $files += Get-Item -LiteralPath (Join-Path $folder 'COPYRIGHT') }
    }
    if ($package.license -ne 'Unicode-3.0' -and $package.license -match 'Unicode-3.0' -and $files.Name -notcontains 'LICENSE-UNICODE') { throw "缺少 $($package.name) 的 Unicode 许可文件" }
    foreach ($f in $files) { $licenses += [IO.File]::ReadAllText($f.FullName) }
}
[IO.File]::WriteAllText("$PSScriptRoot/releases/LICENSE.txt", ($licenses -join ([Environment]::NewLine * 2)))
# 只使用明确指定的证书。签名或时间戳失败时中止，防止发布未签名的替代件。
if ($SigningThumbprint -or $TimestampServer) {
    if ($SigningThumbprint -notmatch '^[a-fA-F0-9]{40}$' -or $TimestampServer -notmatch '^https?://') {
        throw '签名需要证书指纹和证书颁发机构提供的时间戳地址'
    }
    $cert=Get-Item -LiteralPath "Cert:/CurrentUser/My/$SigningThumbprint"
    if (!$cert.HasPrivateKey -or $cert.NotBefore -gt (Get-Date) -or $cert.NotAfter -le (Get-Date)) { throw '签名证书不可用' }
}
foreach ($part in @('program','setup')) {
    & ./target/release/pack.exe "--$part"
    if ($LASTEXITCODE -ne 0) { throw "版本和图标嵌入失败 $part" }
    $name = if ($part -eq 'program') { 'ClothesRack' } else { 'ClothesRackSetup' }
    $path = Join-Path $PSScriptRoot "releases/$name.exe"
    if ($SigningThumbprint) {
        $signed = Set-AuthenticodeSignature -LiteralPath $path -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $TimestampServer
        $check = Get-AuthenticodeSignature -LiteralPath $path
        if ($signed.Status -ne 'Valid' -or $check.Status -ne 'Valid' -or !$check.TimeStamperCertificate -or $check.SignerCertificate.Thumbprint -ne $SigningThumbprint) {
            throw "$name 签名或时间戳校验失败"
        }
        Write-Output "$name 已完成签名和时间戳验证"
    } else {
        # 常规开源包明确标记未签名。存在异常签名时停止，防止把校验错误当作普通未签名。
        $check = Get-AuthenticodeSignature -LiteralPath $path
        if ($check.Status -ne 'NotSigned') { throw "$name 的签名状态与未签名构建不符，实际为 $($check.Status)" }
        Write-Output "$name 未签名，请同时提供 SHA-256 文件和来源说明"
    }
}
$dir = Join-Path $PSScriptRoot ('previews/verify-' + [Guid]::NewGuid().ToString('N'))
if ($Verify) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
foreach ($name in @('ClothesRack','ClothesRackSetup')) {
    $exe = Join-Path $PSScriptRoot "releases/$name.exe"
    if ($Verify) {
        if ($name -eq 'ClothesRack') {
            # 隐藏启动后首次显示输入框的行为只能由新进程验证，主流程已打开过其他窗口。
            $sceneDir = (New-Item -ItemType Directory -Path (Join-Path $dir 'scene')).FullName
            $scene = Start-Process -FilePath $exe -ArgumentList '--verify','--scene-test' -WorkingDirectory $sceneDir -WindowStyle Hidden -PassThru
            if (-not $scene.WaitForExit(30000) -or $scene.ExitCode -ne 0) { throw "新建场景验收失败，请检查 $sceneDir" }
            # 使用独立目录验证拖入、键位、图文便签、场景切换和长图，不占用用户的剪贴板和配置。
            $desktopDir = (New-Item -ItemType Directory -Path (Join-Path $dir 'desktop')).FullName
            $desktop = Start-Process -FilePath $exe -ArgumentList '--verify','--desktop-test' -WorkingDirectory $desktopDir -WindowStyle Hidden -PassThru
            if (-not $desktop.WaitForExit(90000) -or $desktop.ExitCode -ne 0) { throw "桌面功能验收失败，请检查 $desktopDir" }
        }
        $process = Start-Process -FilePath $exe -ArgumentList '--verify' -WorkingDirectory $dir -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(150000)) { throw "验证未完成，请检查 $dir" }
        if ($process.ExitCode -ne 0) { throw "$name 验证失败，请检查 $dir" }
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$exe.sha256" -Value "$hash  $name.exe" -Encoding ascii
    Write-Output "$name.exe  $hash"
}
if ($Verify) {
    $installed = Get-ChildItem -LiteralPath $dir -Recurse -File -Filter 'ClothesRack.exe'
    if ($installed.Count -ne 1 -or (Get-FileHash -LiteralPath $installed.FullName).Hash -ne (Get-FileHash -LiteralPath 'releases/ClothesRack.exe').Hash) { throw '安装后哈希不一致' }
    Write-Output "已验证 $dir"
}
