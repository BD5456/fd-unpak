# fd-unpak

**Fallen Doll / Paralogue 0.91 的 PAK 解包器。** 内置该版本主包使用的 AES
密钥，直接解开 `Pak01.pak`–`Pak30.pak` 的加密索引和加密文件数据，并支持
全部 `zz_*` 更新包。用它可以把游戏解成可检索、可导入引擎工具的目录树。

> 仅用于你拥有或获授权使用的游戏副本，供学习、兼容性研究和 mod 制作。
> 本仓库不包含游戏资源，也不修改游戏安装目录。游戏资源与商标归其权利人所有。

[![CI](https://github.com/BD5456/fd-unpak/actions/workflows/ci.yml/badge.svg)](https://github.com/BD5456/fd-unpak/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

## 解决了什么

0.91 的 30 个主包是 **PAK v12 + AES-256-ECB 加密 index + 加密载荷 + Zlib**。
通用 Unreal PAK 工具会看到 `encrypted index` 但没有 key，于是只能列出
`0/30`。这个构建没有额外的“FD 私有算法”，缺的就是那把 32 字节的游戏专用
密钥。本工具内置该密钥，因此不需要再手工准备 key：

```text
12c37e2a2f212e95f731c1adbf26aac5d1485491500b6f31885759b09ec3193c
```

实测范围（详见 [验证记录](docs/VERIFICATION.md) 和 [格式笔记](docs/FORMAT.md)）：

| 包 | 版本 | 索引 | 载荷 | 条目数 |
|---|---|---|---|---:|
| `Pak01.pak`–`Pak30.pak` | PAK v12 | AES 加密 | AES + Zlib | 154,953 |
| `zz_*` 更新包（10 个） | PAK v7 | 未加密 | 未加密、未压缩 | 3,612 |
| **合计** | | | | **158,565** |

全部 158,565 个条目都已实际解码并读取通过。把 40 个包叠成一份时共有
157,429 个唯一输出文件（1,136 个条目被后面的更新包覆盖），未压缩总计约
50.92 GiB。

## 下载并运行

从 [Releases](https://github.com/BD5456/fd-unpak/releases) 下载
`fd-unpak-v0.1.0-windows-x86_64.zip`，解压后得到 `fd-unpak.exe`。它是单个
便携可执行文件，无需安装 .NET、Python 或 Unreal Engine。

在 PowerShell 里：

```powershell
# 看一个主包的版本、挂载点、加密与压缩情况
.\fd-unpak.exe info "D:\Games\FallenDoll\Paralogue\Content\Paks\Pak01.pak"

# 先预览将要做什么；不会创建文件
.\fd-unpak.exe extract "D:\Games\FallenDoll" -o "D:\FallenDoll-Unpacked" --dry-run

# 解全部 40 个包（可以传 Paks 目录，也可以直接传游戏根目录）
.\fd-unpak.exe extract "D:\Games\FallenDoll" -o "D:\FallenDoll-Unpacked"

# 只解某个角色，支持 * 和 ?，不区分大小写
.\fd-unpak.exe extract "D:\Games\FallenDoll" -o "D:\FD-ADA" --only "Paralogue/Content/Characters/ADA/*"

# 逐条解码所有文件，检查 key 与数据完整性
.\fd-unpak.exe verify "D:\Games\FallenDoll"
```

输出目录的形状是游戏根目录的相对路径，例如：

```text
D:\FallenDoll-Unpacked\Engine\Content\...
D:\FallenDoll-Unpacked\Paralogue\Content\Characters\ADA\Body\MESH_ADA_Body.uasset
D:\FallenDoll-Unpacked\Paralogue\Content\Characters\ADA\Body\MESH_ADA_Body.uexp
```

### 命令

| 命令 | 作用 |
|---|---|
| `info <INPUT>...` | 显示 v12/v7、挂载点、加密 index、加密条目数、压缩方式、文件数 |
| `list <INPUT>... [--only GLOB]` | 每个文件一行的相对路径列表，适合重定向/管道 |
| `extract <INPUT>... -o DIR [--only GLOB] [--dry-run] [--force]` | 解包；多个包可叠加为一个目录 |
| `verify <INPUT>... [--only GLOB]` | 每个包逐个条目解密、解压并读到底，检查能否完整解码 |

- `<INPUT>` 可以是 `.pak` 文件或目录。目录里有 `.pak` 子文件时直接扫描；传入
  游戏根目录时会自动找 `Paralogue/Content/Paks`。
- `--only` 按**相对游戏根目录**的路径匹配，可重复传多次，多次之间是 OR。
  例如 `--only "Paralogue/Content/Characters/ADA/*"` 或
  `--only "*.uasset"`。
- 目录输入按 `Pak01`、`Pak02`、……、`Pak30`，再接 `zz_*` 更新包的自然顺序
  处理；同一输出路径**后处理的包覆盖先处理的包**。这一顺序与游戏日志里
  `zz_Updates91d`、…、`zz_Updates91`、`Pak30`、…、`Pak01` 的挂载枚举顺序
  对应：`zz_Updates91d` 是这组更新里最终优先的包。
- 你自己显式传多个 `.pak` 文件时，按参数给定的顺序处理，后一个覆盖前一个。
- 输出目录非空时默认拒绝写入，避免把别的目录覆盖乱；确实要重跑时加
  `--force`。`--dry-run` 只打印计划，不会创建目录。
- 只支持 0.91 使用的 Zlib/Gzip 解压；本构建不需要 Oodle、Zstd、LZ4。

### 换版本 / 换 key

默认使用内置的 0.91 Rehost key。若之后版本更换了密钥，可以这样传：

```powershell
.\fd-unpak.exe --key "64位十六进制或base64的32字节key" info "D:\...\Pak01.pak"

# 也可以用环境变量，避免命令历史里留下 key
$env:FD_UNPAK_KEY = "你的key"
.\fd-unpak.exe extract "D:\Games\FallenDoll" -o "D:\FallenDoll-Unpacked"
```

如果 key 不对，会得到明确错误：
`wrong AES key or unsupported PAK layout`。`--key` 是全局参数，放在子命令前后
都可以。

## 从源码构建

需要近期的 Rust 稳定版（开发与测试使用 1.93.1，x86_64-pc-windows-msvc）：

```powershell
git clone https://github.com/BD5456/fd-unpak.git
cd fd-unpak
cargo test --workspace
cargo build --release
.\target\release\fd-unpak.exe --help
```

依赖全部来自 crates.io 并按 `Cargo.lock` 锁定；没有运行期网络访问。Linux /
macOS 也可以从源码构建，但当前正式发布的二进制是 Windows x86_64。CI 在
Ubuntu 与 Windows 上运行 `cargo fmt --check`、测试和 release 构建。

## 技术要点

- 主包 footer 共 221 字节，`Version=12`、`bEncryptedIndex=1`，压缩槽是
  `Zlib`；index 与文件 payload 都用同一把 32 字节 key 做 AES-256-ECB。
  解包流程是“解密 index → 找到条目 → 解密对齐到 16 字节的载荷 → Zlib 解压”。
- key 来自本机 0.91 Rehost 兼容包的 pakkey 路线；本地服务脚本的
  `PAKKEY_HEX`、客户端缓存和实际 pak 解密互相验证过。完整结构见
  [docs/FORMAT.md](docs/FORMAT.md)。
- 只读解析库来自 [trumank/repak](https://github.com/trumank/repak) 0.2.3
  （MIT/Apache-2.0，本仓库按 MIT 使用），本仓库只保留读路径所需代码并补了
  v12 读取细节。我们没有把 `.pak` 写回/重打包功能放进这个工具——解包和
  改完后如何合法地打包是另一件事，且 0.91 的主包加密与写入需要额外验证。
- `extract` 会剥掉挂载点的 `../../../`，只在输出目录内生成相对路径，并
  拒绝绝对路径、盘符、`..` 逃逸和 Windows 保留设备名。工作线程各持自己的
  pak 文件句柄；同一输出只写入 overlay 后的最终版本。

## 限制

- 不绕过游戏授权，不修改可执行文件，不联网，也不包含任何游戏资产。
- key 是分构建的；0.91 之外的未来版本可能需要新的 `--key`。本仓库不承诺
  某个 key 对所有版本都有效。
- 0.91 的 30 个主包拥有全部 154,953 个条目；此前只从更新包解出的 64 个
  人物/服装网格只是更新包的内容，现在可以继续从主包里取出其余角色、贴图、
  地图和引擎资源。解出来之后如何导入 Blender、CUE4Parse、UModel 等，仍取决
  于对应工具对 UE5 资产的版本支持。
- 解包可能占用约 51 GiB 磁盘，且文件很多；先 `--dry-run` 或用 `--only`
  缩小范围。

## 许可与致谢

本仓库代码以 [MIT License](LICENSE) 发布。`repak` 原作者为 Truman Kilen
与 spuds；其 MIT 版权声明和许可证一并保留在 [LICENSE](LICENSE) 与
[NOTICE](NOTICE)。特别感谢 repak 在 Unreal PAK 解析上打下的基础。

---

### English summary

`fd-unpak` is a portable Rust CLI that unpacks the Fallen Doll / Paralogue
0.91 PAK archives. The 30 `Pak01`–`Pak30` archives are standard UE PAK v12
with an AES-256-ECB encrypted index and payloads; the build-specific key is
built in. Ten unencrypted v7 `zz_*` update paks are supported as overlays.
Use `fd-unpak extract <game-dir> -o <out-dir>` to extract, `fd-unpak verify
<game-dir>` to decode-check every entry, and `--key` to override the key for
another build. No game files are included. Code is MIT-licensed; see
[LICENSE](LICENSE) and [NOTICE](NOTICE).
