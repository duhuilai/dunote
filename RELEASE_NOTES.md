# v0.2.38

本次更新彻底移除 AI 请求对 Tauri HTTP 插件的依赖，修复部分设备仍出现 `missing client-config header` 的问题。

## AI 连接

- AI 文本生成改由应用自带网络层发起，不再依赖 `plugin-http` 的 IPC 协议元数据。
- 录音转写同样使用应用网络层，并保持 OpenAI-compatible `/audio/transcriptions` 接口兼容。
- 网络请求继续支持自定义供应商 Base URL、API Key 与超时时间。
- 保留 HTTPS 校验，仅本机 `localhost` / `127.0.0.1` / `::1` 允许 HTTP。
- 错误信息继续隐藏 API Key，并区分超时、网络连接、鉴权与模型错误。

## 升级说明

- Windows 请安装 `duNote_0.2.38_x64-setup.exe` 或 MSI。
- macOS 请安装 `duNote_0.2.38_aarch64.dmg`。
- 安装后可在设置页底部或侧边栏确认版本号为 `0.2.38`。
- 如果旧版仍显示 `missing client-config header`，请先完全退出旧进程，再运行新版安装包。
