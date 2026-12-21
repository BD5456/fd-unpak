# Fallen Doll / Paralogue 0.91 PAK 加密笔记

这里记录的是把 30 个主包打开之后确认的格式，不涉及修改游戏文件。

## 结论

主包没有发现“FD 私有密码算法”。`Pak01.pak`–`Pak30.pak` 使用 Unreal Engine 的
标准 PAK v12 布局：

- 文件尾是 PAK v12 footer，`bEncryptedIndex = 1`；
- index 用 **AES-256-ECB** 加密，无 IV、无 padding（密文长度是 16 的倍数）；
- index 里的文件条目带 encrypted 标志，载荷同样用这把 AES key 加密；
- 文件载荷的压缩方式为 Zlib；
- 之前通用工具打不开，是因为没有游戏专用 AES key，而不是 repak 的 v12
  读取器读不了这个变体。用对 key 后，索引和文件都可以按标准流程解开。

10 个 `zz_*` 更新包是 PAK v7，索引未加密、文件数据未加密、未压缩。

## 0.91 构建使用的 key

32 字节，十六进制：

```text
12c37e2a2f212e95f731c1adbf26aac5d1485491500b6f31885759b09ec3193c
```

对应标准 base64：

```text
EsN+Ki8hLpX3McGtvyaqxdFIVJFQC28xiFdZsJ7DGTw=
```

这份 key 是 0.91 Rehost 版本客户端实际用来读 pak 的 key。本地兼容包里的
`本地授权服务器.py` 在 `PAKKEY_HEX` 处也明文保存了同一个值。它只对这一个
构建有效；游戏更新后如果更换 key，请用 `--key` 传入新值。

## PAK v12 footer

从文件尾向前 221 字节开始：

| 偏移 | 长度 | 字段 |
|---:|---:|---|
| 0 | 16 | EncryptionKeyGuid（0.91 主包为全 0） |
| 16 | 1 | bEncryptedIndex（主包为 1） |
| 17 | 4 | Magic，`0x5A6F12E1` |
| 21 | 4 | Version，主包为 12 |
| 25 | 8 | IndexOffset |
| 33 | 8 | IndexSize |
| 41 | 20 | IndexHash（SHA-1） |
| 61 | 160 | 5 个压缩方式名称槽，每个 32 字节（主包第 1 个是 `Zlib`） |

`IndexOffset` 指向的 index 使用 AES-256-ECB 解密后，内部是 UE5 的完整目录
索引和 encoded entry 记录的组合。`repak` 的 v12 读取流程会处理 path hash
index、full directory index 和 UTF-8 目录字符串。

文件载荷先按 encrypted 标志用同一个 key 做 AES-256-ECB 解密，再按压缩槽
解压。加密载荷在存储时会按 16 字节对齐，解密后截断回条目记录的长度。

## 一个可重复的最小判断

以 `Pak02.pak` 为例：

- 文件大小 6,314,104 字节；
- footer 里 `Version=12`、`bEncryptedIndex=1`；
- `IndexOffset=6310715`、`IndexSize=2368`，`2368 % 16 == 0`；
- 用上面的 key 解出的 index 开头是 `14 00 00 00` + `../../../Paralogue/`，
  接着是条目数 11 和文件名；
- 把 11 个条目全部解出来，与独立重算的文件内容哈希逐项一致。

## 版本差异与边界

- 更新的构建可能更换 AES key；工具会在 key 不对时报告
  `wrong AES key or unsupported PAK layout`。
- 本工具启用了 Zlib/Gzip 解压，且不包含 Oodle/Zstd/LZ4。0.91 的 40 个包
  用不到这些编码；如果未来构建改用它们，需要补相应解码器。
- 0.91 的 30 个主包共有 154,953 个条目，全部是 encrypted payload；10 个
  更新包共有 3,612 个条目。全部 158,565 个条目读取和解码通过。
- 解包不会修改游戏安装。`extract` 只是在输出目录里生成文件。
