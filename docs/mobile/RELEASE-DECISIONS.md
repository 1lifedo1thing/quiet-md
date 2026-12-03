# iOS 正式版：自己拍板的决定

推到「可以提交 App Store」时按产品原则自己定的事，一条一行，写清楚为什么。用户第二天可以逐条推翻。

- 2026-12-04 合并：feat/mobile-sync 合进 feat/cloud-sync（dffbaf53）；`local.rs` 的 `UreqHttp` 保留 iOS 排除（iOS 走 NSURLSession）；`shared-mock/library-zh` 两边都改过，按合并后的指南源码用 `build.py --lang zh` 重新生成，不手拼。
- 2026-12-04 打包用 xcodegen 生成 Xcode 工程（`packaging/ios/project.yml`，工程不进仓库）：App Store 要求 asset catalog 图标、dSYM、归档和自动签名，手搓 .app 做不到；工程没有自己的源码，构建阶段跑 cargo 把 `quiet_md` 放进 bundle，Xcode 负责签名和归档。日常真机调试仍用 device.sh（不改签名、不碰账号）。
- 2026-12-04 环境按编译配置区分：Release（App Store）连 `https://api.quiet.md`，Debug 和 device.sh 默认连 staging；地址在编译时写进二进制（`QUIET_CLOUD_API`），正式包里没有切环境的入口。
- 2026-12-04 版本号用工作区的版本（三个 Cargo.toml），build 号用 HEAD 的提交数：同一条分支上只增不减，不用手维护；`BUILD=<n>` 可以覆盖。
- 2026-12-04 隐私清单只声明真用到的：邮箱、名字、用户 ID、用户内容（都只为功能、都关联账户、都不追踪）；Required Reason API 只有文件时间戳（C617.1，容器内）和开机时间（35F9.1，Rust `Instant` 的 mach_absolute_time）。没有磁盘空间、UserDefaults 的调用，不声明。
- 2026-12-04 `ITSAppUsesNonExemptEncryption = false`：只用系统 TLS 和 HTTPS，属于豁免，免得每次上传都问出口合规。
- 2026-12-04 不需要任何权限说明文案：App 不用相机、相册（插图走系统文件选择器，不需要授权）、定位、通讯录、麦克风；剪贴板用 UIPasteboard 读写不需要声明。以后加了再补。
- 2026-12-04 启动画面用 `UILaunchScreen` + 资源目录里的页面底色（浅色白、深色近黑），不放 Logo：GPUI 首帧很快，Logo 一闪而过反而像卡顿；视觉明天用户可以改。
