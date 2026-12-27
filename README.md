<p align="center">
  <img src="assets/ClothesRack.png" width="96" height="96" alt="晾衣架图标，麻绳上夹着图片和便签">
</p>

<h1 align="center">晾衣架 · ClothesRack Rust</h1>

<p align="center">把截图、便签和文件挂在屏幕上沿，随手录屏、提取表格或整理资料。</p>

<p align="center">
  <a href="https://github.com/weisun23/ClothesRack-Rust/releases/latest/download/ClothesRackSetup.exe">下载安装器</a> ·
  <a href="https://github.com/weisun23/ClothesRack-Rust/releases/latest/download/ClothesRack.exe">下载免安装版</a> ·
  <a href="https://github.com/weisun23/ClothesRack-Rust/releases">所有版本</a> ·
  <a href="docs/使用手册.md">使用手册</a> ·
  <a href="CONTRIBUTING.md">参与开发</a> ·
  <a href="README.en.md">English</a>
</p>

![多根挂杆在屏幕上沿叠放，当前杆的图片放大显示](docs/images/rack-rainbow.png)

适用于 **Windows 10 / 11 x64**。使用 Rust、Win32 和 GDI+ 实现。平时常驻托盘，无需浏览器运行时。当前正式版为 [4.0.0](https://github.com/weisun23/ClothesRack-Rust/releases/tag/v4.0.0)。

## 第一次使用

1. 运行 `ClothesRackSetup.exe` 安装，或直接运行 `ClothesRack.exe`。首次安装可勾选登录启动，升级会保留原有设置。
2. 按 **Ctrl+Alt+S**，拖动框选后按 **Enter** 复制，或按 **F3** 把截图固定到桌面。
3. 按 **Ctrl+Alt+T** 展开挂架。把文件、文件夹、图片或软件快捷方式拖到杆上，在想放的位置松手。鼠标停在图片上可看居中大图。
4. 在托盘右键菜单打开「偏好设置」。按 **Ctrl+F** 可以找设置，快捷键冲突时可改成其他组合键。

![快捷操作页，首页的图片和文字默认隐藏](docs/images/首页.png)

## 4.0.0 更新亮点

在「偏好设置 → 关于与更新」中检查更新，或直接运行上方安装器。升级保留已有资料、快捷键和登录启动设置。

| 想做什么 | 从哪里开始 |
| --- | --- |
| 截图转表格 | 框选后点「… → 将选区发送到工具 → 识别表格」。双击单元格校对，按 Shift 选区，复制或导出 Excel、CSV、TSV。 |
| 阅读外语截图 | 框选后点「… → 截图翻译」。默认使用中英离线词库，支持导入自己的词条。使用自配服务时，逐次确认即将发送的文字。 |
| 录一段操作 | 从托盘「截图工具」或工具箱进入屏幕录制。选择范围和 MP4 或 GIF，完成后可以拖动时间滑块、框选画面裁剪副本。 |
| 管理待办 | 在文字信封中右键一条记录，选择桌面便签，直接勾选任务、设置提醒。关闭便签会保留原文。 |
| 跨目录整理文件 | 把文件或文件夹拖入「文件中转站」，批量复制、分类、改名或打包。 |
| 保存一套步骤 | 打开「工具组合」选择提字清理、JSON 转工作簿或图片压缩水印。右键挂架工具箱可再次调用。 |

![合成挂件的界面演示，切换挂杆与全局材质](docs/images/挂架演示-4.0.gif)

[录屏与裁剪](docs/使用手册.md#录屏与演示) · [表格与翻译](docs/使用手册.md#截图转表格与翻译) · [便签和连续粘贴](docs/使用手册.md#桌面便签和连续粘贴) · [工具组合和文件中转](docs/使用手册.md#工具组合和文件中转) · [常见问题](docs/常见问题.md)

### 挂架、截图和设置

- 「外观材质」可以切换极简显示，右键杆名选择标识色。预览大图时用滚轮缩放、拖动平移、双击看原尺寸。右键偏好设置项收藏后，点星标可快速定位。
- 截图通知能选择三个常用操作，悬停「…」展开更多选项。新增网页无边框表格和连续文字区域候选，滚动长图会根据位移调整节奏。分享前可以逐行复核脱敏效果。
- 在「搜索全部」勾选图文后可建立混合粘贴队列。智能分类、敏感内容定时清除和截图建议可独立开启。

**分享脱敏图片请导出并核对 PNG。** 使用 **Ctrl+Shift+E** 保存的可编辑工程含遮挡前的选区。

[挂架分组](docs/images/挂架分组.png) · [快捷启动](docs/使用手册.md#快捷启动与工具联动) · [截图标注](docs/images/聚光灯与放大标注.png) · [外观预览](docs/images/配色字号预览.png) · [批量工具](docs/使用手册.md#批量图片与文件) · [存储与回收](docs/使用手册.md#存储管理与记录回收站)

## 搜索侧边预览和保留规则

搜索图片时，小图贴在窗口外侧。切到下一行或离开搜索窗口，预览立即收起。普通面板可以从 Windows 任务栏切回，收起后仍只在托盘运行。

在「图片篮子」和「文字信封」分别设置保留天数，也可选数量门槛。比如超过 500 条才清理 30 天前的文字。图片只清理记录，原图保留。新安装默认关闭。

[搜索侧图](docs/images/搜索默认预览.png) · [图片保留规则](docs/images/图片保留规则.png) · [文字保留规则](docs/images/文字保留规则.png) · [使用说明](docs/使用手册.md#为图片和文字分别设置保留规则)

## 本机工具箱

挂架右侧、侧栏和托盘都能打开工具箱。当前版本提供 128 个入口，包含 104 个工具工作页和 24 个应用及系统快捷操作。首次打开工具箱时窗口居中，可以直接拖动或缩放。下次打开会还原位置、大小和最大化状态。切到工具箱时顶部材质预览会收起，切回外观页时恢复。点星标后，右键挂架上的工具箱就能直达收藏项。**Ctrl+K** 搜工具，**Ctrl+Enter** 运行，**Ctrl+F** 查结果。

![在独立窗口里整理两份 JSON 文档](docs/images/工具-多文档.png)

[挂架右侧入口](docs/images/工具箱挂架示例.png) · [工具目录](docs/images/工具箱.png) · [表格预览](docs/images/工具-表格.png) · [文本对比](docs/images/工具-对比.png) · [单位换算](docs/images/工具-换算.png) · [偏好设置](docs/images/偏好-0.png) · [使用说明](docs/使用手册.md#工具箱与图片篮子)

## 3.1 挂架外观预览

[四款新主题](docs/images/挂架四款-3.2.png) · [多杆叠放](docs/images/多杆叠放.png) · [选择挂架材质](docs/使用手册.md#选择挂架材质)

3.1 版在「外观材质」中增加了暖光灯串、樱花藤蔓、海盐编绳和月夜星河。鼠标移到样卡上可试看，点击应用到整个晾衣架。多杆切换时挂点不动，前排显示完整材质，后排保留细线和小缩略图。

## 3.0 有哪些新用法

- **拖出挂件**。左键拖到资源管理器或其他应用，右键拖出可直接贴在桌面。按 **Esc**、拖回挂架或在「取消」区松手可放弃。两个按键的动作都能在「偏好设置 → 鼠标」更改。
- **截图通知**。默认显示 4 秒，点击别处立即消失。鼠标移到卡片上暂停，移开重新计时。在「偏好设置 → 截图」调整到 1～60 秒，或关闭通知。
- **选区提字和拼接**。框选后按 **Y** 提字、**Shift+Y** 识别表格、**Shift+M** 遮挡疑似敏感行。按 **J** 留下第一块，框选下一块后按 **U** 竖拼或 **Shift+U** 横拼。分享前请检查遮挡和识别结果。
- **管理素材**。图片篮子支持标签、月份、查重、双图对比、批量转换、拼图和 PDF。贴图管理可批量调整、定位和保存布局。右键杆名可设置智能接收，右键挂件可设到期时间。

![使用对比滑块查看两张合成截图的差异](docs/images/双图对比.gif)

[查看工具箱](docs/images/工具箱.png) · [选择材质](docs/images/材质.png) · [配置鼠标](docs/images/偏好-9.png) · [查看更新记录](CHANGELOG.md)

## 常用操作

| 想做什么 | 操作 |
| --- | --- |
| 截取滚动页面 | 从首页选择「滚动长截图」，或框选后按 **L**。在框内向下滚动，**F7** 暂停或继续，**F8** 完成。 |
| 标注、取色、扫码 | 框选后按 **N** 标序号，按 **C** 复制色值，按 **Q** 离线识别二维码。结果只读，不自动打开网址或写入剪贴板。 |
| 固定多张图 | 在图片篮子里勾选多张后点「钉图」。**Ctrl+Alt+V** 从剪贴板贴图，**L** 锁定贴图位置。 |
| 整理挂件 | 拖动挂件跨杆排序，拖动左侧杆名调整杆序。右键杆名可以防止下拉清空。 |
| 查找资料 | **Ctrl+Alt+空格** 搜索图片、文字和挂件。以空格分隔多个关键词。图片可用本机 OCR 建立索引，默认仅本次有效。 |
| 编辑文字 | 在「文字信封」中修改历史记录或当前剪贴板。可以仅保存、保存并复制、合并多条或格式化 JSON。 |

[截图和长截图详解](docs/使用手册.md#截图与滚动长截图) · [全部操作](docs/使用手册.md#常用操作) · [旧版迁移](docs/使用手册.md#迁移前须知) · [功能对照](docs/功能对照.md)

## 数据会保存在哪里

安装版和普通免安装版默认使用 `%LOCALAPPDATA%\ClothesRack-Rust`。卸载会保留个人资料。剪贴板自动收集、首页内容预览、每日备份、OCR 索引落盘、未完成选区恢复、记录回收站和工具工作恢复均默认关闭。图片和文字可以分别选择是否收集、是否在首页展示。

需要独立资料时，把免安装版放到可写目录，在旁边新建空文件 `ClothesRack.portable`，或用 `--portable` 参数启动。资料将写在旁边的 `PortableData`。单独携带程序和此目录时请保护好其中的私人内容。

演示时可从「偏好设置 → 隐私」打开演示模式，隐藏挂架和贴图并暂停自动收集，右键托盘退出。仅需同步界面、快捷键和手势时，请在「偏好设置 → 存储 → 迁移与便携偏好」选择「导出偏好」。完整迁移目录含明文记录和图片，请妥善保管。

**下拉清空会处理整根杆的内容。** 本版登记的自有截图会移到回收站，便签文字会删除，文件、文件夹、快捷方式和其他外部原件只取下。按住拖回再松手可取消。重要资料请先备份。

更新检查默认开启，通过 GitHub 获取版本信息，可在「偏好设置 → 关于与更新」关闭。截图、提字与二维码识别均在本机处理。联网翻译需要设置兼容 OpenAI 的服务，发送前可检查和删改文字，图片不会上传。录屏的按键提示、麦克风和系统声音默认关闭。详情见[隐私与本地数据](docs/隐私与本地数据.md)。

## 下载与验证

当前发布的 EXE 未做代码签名。从[正式发布页](https://github.com/weisun23/ClothesRack-Rust/releases/latest)下载 EXE 和同名的 `.sha256` 文件。把两者放在同一目录，在 PowerShell 中运行以下命令。免安装版将文件名改为 `ClothesRack.exe`。

```powershell
$file = 'ClothesRackSetup.exe'
$expected = (Get-Content -LiteralPath "$file.sha256" -Raw).Trim().Split(' ')[0]
if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $expected) {
    throw '文件摘要不一致，请勿运行'
}
'文件摘要一致'
```

摘要用于核对文件与发布附件是否一致。使用免安装版时可同时下载 `LICENSE.txt` 放在程序旁。遇到安全软件拦截，请参阅[安全说明](SECURITY.md)。

## 构建与参与

在 Windows x64 上使用 PowerShell 7 和 Rust 稳定版。仓库提供本地构建脚本，已验证 `x86_64-pc-windows-gnu` 工具链。建议将项目放在英文路径。

```powershell
git clone https://github.com/weisun23/ClothesRack-Rust.git
Set-Location ClothesRack-Rust
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component rustfmt --component clippy
rustup override set stable-x86_64-pc-windows-gnu
./build.ps1 -Verify
```

产物在 `releases/`，验收样本在 `previews/`。查看[贡献指南](CONTRIBUTING.md)、[测试记录](docs/验收.md)和[已知限制](docs/功能对照.md#仍有差异)。欢迎通过 [Issues](https://github.com/weisun23/ClothesRack-Rust/issues/new/choose) 反馈问题或建议。涉及安全漏洞时请使用[私下报告渠道](SECURITY.md)。

## 许可与致谢

源代码使用 [MIT 许可](LICENSE)。项目源于 Windows 版 ClothesRack，设计参考 [Alejandro Buján 的 Tendedero](https://github.com/alejandrobujan/tendedero)。本项目有独立的名称、图标和 Windows 实现，未获上游作者背书。上游名称与图标的使用限制和第三方声明见 [NOTICE](NOTICE)。
