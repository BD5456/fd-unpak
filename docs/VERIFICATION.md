# 验证记录

日期：2026-12-22  
环境：Windows x86_64，Rust 1.93.1  
样本：Fallen Doll / Paralogue 0.91 Rehost 本地版，`Paralogue/Content/Paks`
下全部 40 个包；游戏文件只在本机读取，没有进入仓库或发布包。

## 1. 索引与元数据

用 `fd-unpak info <Paks目录>` 逐个打开目录内所有 `.pak`：

| 检查项 | 结果 |
|---|---:|
| PAK v12 主包 | 30 |
| PAK v7 更新包 | 10 |
| 加密 index | 30 个主包（全部） |
| 未加密 index | 10 个更新包（全部） |
| 主包压缩方式 | 30 个都是 `Zlib` |
| 主包 encrypted 文件条目 | 154,953 / 154,953 |
| 更新包 encrypted 文件条目 | 0 / 3,612 |
| 更新包压缩方式 | 10 个都是 `none` |
| 全部文件条目 | 158,565 |

主包 footer 的 `Version` 为 12、`bEncryptedIndex` 为 1；从 footer 读出的
index 用下方 key 做 AES-256-ECB 解密后，均能解析出完整的目录索引。所有 30
个主包的索引都能打开，不是只有小样本。

## 2. 全量内容读取校验

对 40 个包逐个执行内容哈希清单读取（用内置 key，逐条目解密、解压并计算
SHA-256）：

- 40 / 40 个包退出码为 0；
- 输出 158,565 行内容哈希（主包 154,953，更新包 3,612），与索引条目总数
  完全相等；
- 没有解密、解压或读取错误；耗时约 351 秒。

这项校验覆盖所有真实条目，不只是索引：错误 key 解不开 index，也无法得到
这些内容哈希。

另外用发布版 `fd-unpak verify` 对真实包做了同样的逐条解码检查，结果见下方
“发布版命令行检查”。

## 3. 叠加计划与覆盖顺序

`fd-unpak extract <游戏根目录> -o <输出目录> --dry-run`：

```text
Plan: 158565 matched entries -> 157429 unique files (1136 overridden by later archives); 50.92 GiB uncompressed
```

40 个包的目录输入顺序是 `Pak01.pak` → … → `Pak30.pak` → `zz_*` 自然顺序；
后处理的包覆盖先处理的包。实际重叠路径的例子及其完整 64 位 SHA-256：

1. `Paralogue/Content/Characters/ADA/Suit/ADA_Bunny/Mat/M_ADA_Bunny_Headdress.uasset`
   - `Pak08.pak`：`7BE916CD10B06C812A4B7C86B2B83FD2763D9F4F19A13F57C4209137A2D78B15`
   - `zz_Updates91c_Materials_P.pak`：`F454BCC29F1D44E696E8A604E530FA44D67043A421232FCD14267F4D3B56EFFE`
   - 全部包叠加后的输出：`F454BCC29F1D44E696E8A604E530FA44D67043A421232FCD14267F4D3B56EFFE`
2. `Paralogue/Content/AS/Table/DT_CardDropGroup.uasset`
   - `Pak30.pak`：`EB7A85C9E328651DC7ADA43A4CAF9B037AAA6129EE4AF042F2DAD763BB584400`
   - `zz_Port91_Data_P.pak`：`3BF94661F36CC1E184B6BB36E344F0D13C6B96D71E3C6C28AC945ECD6DA08523`
   - 全部包叠加后的输出：`3BF94661F36CC1E184B6BB36E344F0D13C6B96D71E3C6C28AC945ECD6DA08523`

两条都等于后处理包的内容，确认 overlay 确实以更新包为准，而不只是覆盖计划
数字对。

## 4. 发布版命令行检查

- `fd-unpak verify <全部Paks目录> --quiet`：全部 40 个包、158,565 个条目解码
  成功，退出码 0（见下方本机记录）。
- `fd-unpak extract <游戏根目录> -o <临时目录> --only "Paralogue/Config/*.ini"`
  写出 6 个 `.ini` 文件，退出码 0。
- `fd-unpak extract <Pak02> -o <临时目录>` 写出 11 个文件、33,561,850 字节，
  与单独读取的总长度一致；`DefaultEngine.ini` 的 SHA-256 为
  `54a41df6ea0a12bc982a4c45c69ef39f7b0b8e8655804482c3fe14ae18591d40`，与
  `hash-list` 输出一致。
- `fd-unpak --key <64 个 0 的十六进制串> info Pak02.pak` 退出码 1，错误为
  `wrong AES key or unsupported PAK layout`，没有崩溃或误写出文件。
- `fd-unpak verify <全部Paks目录>` 的实际输出：
  `Verified 158565 files (51.98 GiB uncompressed) across 40 archive(s) in 8.0s: all decoded successfully.`
  （系统文件缓存已热时；退出码 0）。

## 5. 自动测试

`cargo test --workspace --locked`：

- `fd-unpak`：4 个单元测试 + 1 个 PAK v12 写入→读取→overlay→解包集成
  测试通过；
- vendored `repak`：2 个单元测试、5 个 resurgence 测试、100 个读取/写入/
  rewrite 测试通过；其中新增的 `roundtrip_v12_none`、`roundtrip_v12_zlib`、
  `roundtrip_v12_gzip` 均通过；
- 合计 112 个测试通过，0 失败。

测试里的 `v12_directory_discovery_overlay_and_extract` 使用 `repak` 现场
生成两个很小的 v12 包，验证自然排序、目录发现、后包覆盖前包、输出目录
与源包分离、非空目录保护和 basename glob；不包含任何游戏资源。

## 复现用 key

```text
hex:    12c37e2a2f212e95f731c1adbf26aac5d1485491500b6f31885759b09ec3193c
base64: EsN+Ki8hLpX3McGtvyaqxdFIVJFQC28xiFdZsJ7DGTw=
```
