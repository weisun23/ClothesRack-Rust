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
```

按下方说明补齐链接工具后再执行测试和发布构建。

在 `rustc -Vv` 的输出中检查 `host`。如果 GNU 链接器提示 `cannot open output file`，先将项目放到不含中文的目录，例如 `D:\dev\ClothesRack-Rust`，再重新构建。本次验证中，带空格的英文路径可以构建，中文路径在链接阶段失败。这个限制只影响源码构建，正常使用不需要安装 Rust。

Windows API 的原生导入需要可用的 `dlltool`。已有完整 MinGW-w64 工具链时可使用 GNU binutils 的 `dlltool.exe` 和 `as.exe`。若使用 LLVM MinGW，将 LLVM 的 `dlltool.exe` 和所需运行库放在本地 `.toolchain/dlltool/`。运行 `./build.ps1 -Verify` 时会配对使用 Rust 自带的 LLD，避免混用不同格式的导入库。此目录不提交，也不随应用分发。

个人调试前请留意，开发版和安装版使用同一份用户数据和单实例锁。想验证行为又不接触个人资料时，请使用下方的隔离验收命令。若目录下有项目专用的 `.toolchain/cargo/bin` 和 `.toolchain/rustup`，构建脚本会优先使用它们。普通克隆无需复制这些目录。

## 从哪里读代码

| 文件 | 负责的功能 |
| --- | --- |
| [src/main.rs](src/main.rs) | Windows 消息循环、托盘、快捷键、截图与后台任务调度 |
| [src/record.rs](src/record.rs) · [媒体](src/record/media.rs) · [裁剪](src/record/trim.rs) | 范围选择、控制条、音画采集、按需加载系统编码器和时间滑块 |
| [src/shot.rs](src/shot.rs) · [src/sticky.rs](src/sticky.rs) · [src/demo.rs](src/demo.rs) | 截图操作卡、后台保存、桌面便签和演示图层 |
| [工具组合](src/tools/flow.rs) · [表格](src/tools/sheet.rs) · [翻译](src/tools/translate.rs) | 本机步骤、OCR 校对、离线词库、逐次联网确认与凭据 |
| [局域网传输](src/tools/lan.rs) | 手动单次接收、配对确认、清单校验、系统附件检查和中断清理 |
| [src/desk.rs](src/desk.rs)、[src/paint.rs](src/paint.rs) | 挂架和面板绘制、交互命中、位图处理及二维码解码 |
| [assets/charms.svg](assets/charms.svg)、[src/model.rs](src/model.rs) | 主题图集和持久化编号。每格 64 像素，按编号从第 17 号「锦鲤迎春」起一行十格，前八行是主图，后七行是配件。既有编号需保留。`src/desk.rs` 的 `SERIES` 控制展示顺序，`CHARMS` 为每款搭配四种格号，从 0 开始计。SVG 图形和渐变的标识不能重名。 |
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
# 若有项目内 LLVM dlltool，先运行 ./build.ps1 -Verify 生成与之匹配的 ld.exe
if (Test-Path -LiteralPath '.toolchain/dlltool/dlltool.exe') {
    $env:Path = "$((Resolve-Path -LiteralPath '.toolchain/dlltool').Path);$env:Path"
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static', '-C', "link-arg=-B$((Resolve-Path -LiteralPath '.toolchain/cargo-lld').Path)/") -join [char]31
}
cargo test --locked --bin ClothesRack
cargo fmt --all --check
cargo clippy --locked --bins --tests -- -D warnings
./build.ps1 -Verify
```

脚本会运行单元测试，构建主程序和安装器，收集第三方许可，在独立桌面验证界面。安装器使用临时目录、测试进程和临时注册表项演练安装与失败回滚。结果在 `previews/verify-*/`，发布文件在 `releases/`。主题验收会生成各系列样卡、单杆和多杆实拍，并检查悬停不写盘、点击应用、翻页和联动回退。仅运行 `cargo build` 不会生成完整的发布资源。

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
| `--record-test` | 离屏合成窗口、MP4 与 GIF 编解码、多段时间轴、遮挡、封面、裁剪、便签和冻结对照，需要 Windows 媒体组件。不采集真实桌面及音频设备 |
| `--workspace-test` | 主题包与搭配、场景往返、附注和分组、搜索、工具结果挂回、ZIP 校对、引导、操作历史、文件悬停与系统 PDF 翻页，使用合成样本 |
| `--note-test` | 原生随手记窗口拖动与八向缩放、长文滚动、单击编辑、换杆、临时草稿、写入失败保护和窗口资源回收。复制行为另用 `--color-test` 在隔离剪贴板中核对 |
| `--desktop-test` | 合成记录验证三种快捷面板、键位撤销、屏幕角与时段规则、真实 OLE 投放、图文便签、工作区、标注编组与横向长图。随 `./build.ps1 -Verify` 单独启动 |
| `--scene-test` | 在新进程首次打开场景名称输入框，核对焦点、取消、关闭、空白名称和连续新建。分别用 `-WindowStyle Hidden` 和 `-WindowStyle Normal` 启动 |
| `--panel-test` | 侧边预览、保留规则、面板切换和窗口坐标 |
| `--ocr-test` | 多图校对、跨页来源、文字定位、译稿失败保护、覆盖和检索，需要本机中文 OCR 语言包 |
| `--scroll-test` | 隔离滚动控件和长图拼接 |
| `--plus-test` | 挂架固定与四档缩放下的点击穿透区域、多选、快捷启动、存储与恢复、截图工程、批注、确认框回车取消、瀑布流与加载 |
| `--tools-test` | 中英文工具页面的输入框范围和按钮命中、文件预览、标签、独立工具窗口、会话超限保护、连续重绘倒计时、步骤编辑、表格往返与局域网双端回环。仅在回环地址监听临时端口 |
| `--tools-stress` | 多轮开关工具箱、切换和取消任务 |
| `--stress` | 216 轮窗口、挂架和预览操作 |
| `--public-test` | **会联网**。专测公开发布页、同版本摘要附件和断点续传，无需 GitHub CLI，不执行安装 |
| `--update-test` | **会联网**。模拟旧版本，读取 GitHub 发布、分段下载和验证安装器，不执行安装 |
| `--rollback-test` | **会联网**。从同一公开仓库读取 4.7.2，模拟中断后续传并核对 Windows 签名状态、摘要及版本，不执行安装与降级 |

可在临时工作目录中将第二个参数换成旧版**合成**配置的绝对路径，以验证配置读取与导入。请勿提交真实的导出文件。更多测试结果和边界见[验收记录](docs/验收.md)。

### 5.1 桌面可选验收

- 若本机启用 Windows Search 并已索引快捷方式，设置环境变量 `RACK_CHECK_CATALOG=1` 后运行 `cargo test --locked --bin ClothesRack windows_catalog_probe_if_requested`。校验开始菜单、非空结果、包含与排除目录，不输出命中的文件名。
- 语音验收需本机已安装中文桌面听写引擎。在独立测试目录中放置名为「双句.wav」的合成 PCM WAV，包含两句间有停顿的普通话，其中一句含「开会」。把 `CLOTHESRACK_TEST_WAV` 指向此文件的绝对路径，在同目录的空子目录下运行 `ClothesRack.exe --verify --desktop-test`。不提供样本时跳过听写，不调用麦克风。
- 发布前只选用内容已核对的合成画面。转写、文件中转等界面可能显示本机路径，不要把整个验收目录提交或上传。

## 主题贡献

制作静态搭配可以从[主题制作说明和示例](docs/主题制作.md)开始。提交内置图案请在 `assets/charms.svg` 使用原创矢量路径，不引入脚本、字体、外部地址或未经授权的第三方素材。保持已有 `MATERIALS` 编号，核对 `SERIES`、`CHARMS`、中英名称和图集映射。提交前运行挂饰完整性、对比度、布局以及 `--workspace-test`，使用合成资料确认深浅色和密集挂载的实拍。

## 提交变更

1. 从自己的分支开始，尽量保持一次变更只解决一个问题。说明改动原因、受影响入口和已执行的测试。
2. 配置变更新增默认值并检查旧版读取。测试多选和清空时覆盖外部文件、快捷方式以及跨场景共享便签，保留原件保护。
3. 界面变更请检查浅色、深色、常用缩放比例、键鼠命中和取消路径。只使用可公开的测试图片和文字。
4. 推送前检查 `git diff --cached --check`、`git diff --cached` 和 `git log -1 --format=fuller`。若希望隐藏个人邮箱，请先在 GitHub 设置中取得自己的 [noreply 地址](https://docs.github.com/en/account-and-profile/reference/email-addresses-reference)，通过 `git config --local user.email` 设置当前仓库的提交邮箱。
5. 更新依赖请同时检查锁文件和发布包中的许可声明。请勿提交本机资料、构建产物、凭据、签名证书或只有你本人有权使用的素材。

## 打包说明

本项目使用本地构建，无需 GitHub Actions。常规构建生成未签名文件。可选签名使用当前用户证书存储区，执行 `./build.ps1 -Verify -SigningThumbprint <证书指纹> -TimestampServer <时间戳地址>`。主程序先签名、再封装，安装器签名后检查证书及时间戳，最后计算摘要。

未传签名参数时，打包脚本要求两个 EXE 的 Authenticode 状态均为 `NotSigned`。若检测到其他状态会停止打包。已签名版本必须通过签名、时间戳及指纹检查。安装器封装的是同一份已处理的主程序，验收时还会比对解出的主程序摘要。可在 PowerShell 运行 `Get-AuthenticodeSignature -LiteralPath ./releases/ClothesRackSetup.exe` 复核安装器，或在「关于与更新 → 版本与签名」查看运行中的主程序。

发布包含 `ClothesRack.exe`、`ClothesRackSetup.exe`、两个同名的 `.sha256` 文件和 `LICENSE.txt`。保持标签、Cargo 版本及 Windows 版本资源一致。自建分发版本需要检查 [更新源](src/update.rs)、名称、图标、应用标识及数据目录，避免与原应用混用。请保留 [LICENSE](LICENSE) 与 [NOTICE](NOTICE) 中的声明。
