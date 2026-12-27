# 安全说明

## 报告可能的漏洞

请使用 GitHub 的[私下报告漏洞](https://github.com/weisun23/ClothesRack-Rust/security/advisories/new)入口。请勿在公开 Issue、PR 或评论中提交漏洞细节、工作邮箱、凭据、真实截图或用户配置。如果入口暂时不可用，请仅在 [Issues](https://github.com/weisun23/ClothesRack-Rust/issues) 中请求维护者提供私下联系渠道，保留具体信息。

尽量提供应用版本、Windows 版本、涉及的功能、最小复现步骤和影响范围。请使用合成数据。如果报告需要附件，请先检查图片内容、文件名、路径、元数据和日志中的个人信息。一般功能建议和界面问题请走[普通反馈](https://github.com/weisun23/ClothesRack-Rust/issues/new/choose)。

## 下载与更新

- 从[正式发布页](https://github.com/weisun23/ClothesRack-Rust/releases/latest)获取当前版本。历史版本及预发布版用于对照和迁移，反馈时请注明具体版本。
- 当前 EXE 未做代码签名。按 [README 中的步骤](README.md#下载与验证)比对 SHA-256。如果摘要不一致，停止运行，核对版本和下载来源。
- 安全软件提示风险时，记录安全产品、检测名称、发生阶段、文件名和摘要。不要关闭防护或给陌生程序添加排除项。可使用 [360 开发者反馈](https://open.soft.360.cn/report.php)或 [ESET 样本复核](https://support.eset.com/en/kb141-submit-a-virus-website-or-potential-false-positive-sample-to-the-eset-lab)，提交前确认文件来自本项目公开发布且没有个人内容。
- 内置更新默认查询 GitHub，可在「偏好设置 → 关于与更新」关闭。安装前程序核对包的产品、版本和摘要。只有主动确认后才下载和运行安装器。

## 本地数据

配置和备份可能包含完整的文字历史、网址和文件路径。截图、贴图快照与选区草稿也可能含私人内容。本项目没有对这些文件另做应用级加密。请勿上传整个数据目录、原始日志、崩溃转储或任何个人备份。详见[隐私与本地数据](docs/隐私与本地数据.md)。

截图翻译默认离线。使用自配服务时请核对目标地址、模型和最终发送的正文，密钥通过单独的 Windows 凭据窗口录入。录制时请确认没有无关窗口或私人音频，保管好成品和未完成的录制文件。工具组合会保存步骤参数，请避免录入秘密。

二维码识别在本机完成，结果以只读文本展示。请自行判断内容是否可信。打开挂载的文件、快捷方式或网页时会调用对应的系统程序。

## 局域网文件接收

接收默认关闭。只在可信网络上手动开启，逐组核对双方显示的配对码。收到非预期请求或有一组不同就取消。配对用于核对当前连接，不能证明对方的真实身份。收到文件仍需检查来源和扩展名。程序会调用 [Windows 附件管理器](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-iattachmentexecute-save)执行本机检查，系统策略和可用的安全软件会影响结果。

应用不会自动发现设备、开放防火墙规则或自动运行接收内容。测试传输时请使用回环连接与合成数据，提交问题时不要贴出真实局域网地址、配对码和私人清单。
