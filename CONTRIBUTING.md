# 参与晾衣架开发

可以从[已有问题](https://github.com/weisun23/ClothesRack-Rust/issues)开始。提交缺陷时写清应用版本、Windows 版本、屏幕缩放、复现步骤、预期和实际结果。截图请用虚构内容复现。可能影响数据安全的问题请先阅读[安全说明](SECURITY.md)。

## 本地构建

使用 Windows 10 或 11 x64、[PowerShell 7](https://github.com/PowerShell/PowerShell/releases) 和 [Rustup](https://rustup.rs/)。下面的命令使用 Windows GNU 工具链，项目已在 Rust 1.100.1 上验证。首次获取工具链和依赖需要网络，依赖版本由 `Cargo.lock` 固定。

```powershell
git clone https://github.com/weisun23/ClothesRack-Rust.git
Set-Location ClothesRack-Rust
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component rustfmt --component clippy
rustup override set stable-x86_64-pc-windows-gnu
rustc -Vv
cargo fetch --locked --target x86_64-pc-windows-gnu
cargo test --locked --bin ClothesRack
```

在 `rustc -Vv` 的输出中检查 `host`。如果 GNU 链接器提示 `cannot open output file`，先将项目放到不含中文的目录，例如 `D:\dev\ClothesRack-Rust`，再重新构建。本次验证中，带空格的英文路径可以构建，中文路径在链接阶段失败。这个限制只影响源码构建，正常使用不需要安装 Rust。

个人调试前请留意，开发版和安装版使用同一份用户数据和单实例锁。想验证行为又不接触个人资料时，请使用下方的隔离验收命令。若目录下有项目专用的 `.toolchain/cargo/bin` 和 `.toolchain/rustup`，构建脚本会优先使用它们。普通克隆无需复制这些目录。

## 从哪里读代码

| 文件 | 负责的功能 |
| --- | --- |
| [src/main.rs](src/main.rs) | Windows 消息循环、托盘、快捷键、截图与后台任务调度 |
| [src/desk.rs](src/desk.rs)、[src/paint.rs](src/paint.rs) | 挂架和面板绘制、交互命中、位图处理及二维码解码 |
| [src/editor.rs](src/editor.rs)、[src/stitch.rs](src/stitch.rs) | 选区、标注、撤销和滚动拼接 |
| [src/pin.rs](src/pin.rs)、[src/transfer.rs](src/transfer.rs) | 贴图组、恢复及 OLE 拖放 |
| [src/model.rs](src/model.rs)、[src/records.rs](src/records.rs) | 配置兼容、资料读写、备份、回收边界与本机 OCR |
| [src/native.rs](src/native.rs)、[src/startup.rs](src/startup.rs) | 系统窗口、剪贴板及登录启动 |
| [src/update.rs](src/update.rs)、[src/setup.rs](src/setup.rs)、[tools/pack.rs](tools/pack.rs) | 更新检查、安装回滚、封装 EXE 和资源 |
| [src/files.rs](src/files.rs)、[src/tools.rs](src/tools.rs) | 批量输出、图片对比、迁移与本机工具箱 |
| [src/organize.rs](src/organize.rs)、[src/lang.rs](src/lang.rs) | 规则和临时挂载、场景、演示与中英文界面 |
| [src/storage.rs](src/storage.rs)、[src/launcher.rs](src/launcher.rs) | 存储统计、记录回收站、启动搜索和建议 |
| [src/editor/project.rs](src/editor/project.rs) | 可编辑选区、标注投影、批注副本与屏幕尺子 |
| [src/tools](src/tools) | 离线转换、批量文件、工具标签、会话和图标 |
| [src/verify.rs](src/verify.rs)、[src/verify/plus.rs](src/verify/plus.rs) | 独立桌面和非交互窗口站的合成验收 |

## 验证改动

```powershell
cargo fmt --all --check
cargo clippy --locked --bins --tests -- -D warnings
./build.ps1 -Verify
```

脚本会运行单元测试，构建主程序和安装器，收集第三方许可，在独立桌面验证界面。安装器使用临时目录、测试进程和临时注册表项演练安装与失败回滚。结果在 `previews/verify-*/`，发布文件在 `releases/`。仅运行 `cargo build` 不会生成完整的发布资源。

按改动选择专项验收。以下示例在一次性目录中运行剪贴板测试。该模式检查窗口站隔离，拒绝在用户桌面写入测试剪贴板。

```powershell
$app = (Resolve-Path -LiteralPath './releases/ClothesRack.exe').Path
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString('N')))
$process = Start-Process -FilePath $app -ArgumentList '--verify','--color-test' -WorkingDirectory $dir.FullName -WindowStyle Hidden -Wait -PassThru
if ($process.ExitCode -ne 0) { throw "专项验收失败，请检查 $($dir.FullName)" }
Get-Content -Path "$($dir.FullName)/check-*/results.txt"
```

| 将第二个参数换成 | 覆盖范围 |
| --- | --- |
| `--ocr-test` | 合成图片的文字识别和检索，需要本机中文 OCR 语言包 |
| `--scroll-test` | 隔离滚动控件和长图拼接 |
| `--plus-test` | 挂架多选、快捷启动、存储与恢复、截图工程、批注、确认框回车取消、瀑布流与加载 |
| `--tools-test` | 工具页面、文件预览、标签、独立工具窗口、会话超限保护、连续重绘倒计时和表格往返 |
| `--tools-stress` | 多轮开关工具箱、切换和取消任务 |
| `--stress` | 216 轮窗口、挂架和预览操作 |
| `--public-test` | **会联网**。专测公开发布页、同版本摘要附件和断点续传，无需 GitHub CLI，不执行安装 |
| `--update-test` | **会联网**。模拟旧版本，读取 GitHub 发布、分段下载和验证安装器，不执行安装 |

可在临时工作目录中将第二个参数换成旧版**合成**配置的绝对路径，以验证配置读取与导入。请勿提交真实的导出文件。更多测试结果和边界见[验收记录](docs/验收.md)。

## 提交变更

1. 从自己的分支开始，尽量保持一次变更只解决一个问题。说明改动原因、受影响入口和已执行的测试。
2. 配置变更新增默认值并检查旧版读取。测试多选和清空时覆盖外部文件、快捷方式以及跨场景共享便签，保留原件保护。
3. 界面变更请检查浅色、深色、常用缩放比例、键鼠命中和取消路径。只使用可公开的测试图片和文字。
4. 推送前检查 `git diff --cached --check`、`git diff --cached` 和 `git log -1 --format=fuller`。若希望隐藏个人邮箱，请先在 GitHub 设置中取得自己的 [noreply 地址](https://docs.github.com/en/account-and-profile/reference/email-addresses-reference)，通过 `git config --local user.email` 设置当前仓库的提交邮箱。
5. 更新依赖请同时检查锁文件和发布包中的许可声明。请勿提交本机资料、构建产物、凭据、签名证书或只有你本人有权使用的素材。

## 打包说明

本项目使用本地构建，无需 GitHub Actions。常规构建生成未签名文件。可选签名使用当前用户证书存储区，执行 `./build.ps1 -Verify -SigningThumbprint <证书指纹> -TimestampServer <时间戳地址>`。主程序先签名、再封装，安装器签名后检查证书及时间戳，最后计算摘要。

发布包含 `ClothesRack.exe`、`ClothesRackSetup.exe`、两个同名的 `.sha256` 文件和 `LICENSE.txt`。保持标签、Cargo 版本及 Windows 版本资源一致。自建分发版本需要检查 [更新源](src/update.rs)、名称、图标、应用标识及数据目录，避免与原应用混用。请保留 [LICENSE](LICENSE) 与 [NOTICE](NOTICE) 中的声明。
