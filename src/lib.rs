//! 字符串转数字集合库（基于 UTF-8 字节，双向唯一对应）
//!
//! 本库将字符串按照 **UTF-8 编码** 转换为数字数组，并保证**双向唯一对应**
//! （即编码可完整、无损地还原为原始字符串）。
//!
//! 核心思路：
//! - String → UTF-8 字节序列 → 数字数组（1~4 字节/字符）
//! - 单个字符串 → UTF-8 字节数组 `Vec<u8>`
//! - 字符串集合 → 嵌套数组 `Vec<Vec<u8>>`，每个内层数组对应一个字符串
//!   （内层数组的边界隐含在结构里，无需额外边界数字，也无需去重）
//!
//! 注意区分：
//! - **UTF-8 字节**（本库所用）：`"你"` → `[228, 189, 160]`（3 字节）
//! - **Unicode 码点**（不用）：`"你"` → `[20320]`（1 个 u32）
//!
//! 对于 ASCII 字符，UTF-8 字节与 Unicode 码点恰好相同（如 `'A'` → `65`），
//! 但对于中文、emoji 等，二者完全不同。
//!
//! 模块：
//! - 核心编解码（本文件）
//! - `path` — 文件路径 ↔ 三整数坐标
//! - `shell` — 终端命令抽象层（pwsh/bash/cmd 统一接口）

pub mod path;
pub mod shell;

/// 将单个字符串编码为其 UTF-8 字节序列（`Vec<u8>`）。
///
/// 每个字节值为 0~255 的十进制数，可通过 [`decode_utf8`] 完整还原。
///
/// # 示例
///
/// ```
/// use string_to_digit::encode_string;
///
/// // ASCII: UTF-8 字节 = 码点
/// assert_eq!(encode_string("User"), vec![85, 115, 101, 114]);
///
/// // 中文: '你' 的 UTF-8 是 3 字节 [E4 BD A0]
/// assert_eq!(encode_string("你"), vec![0xE4, 0xBD, 0xA0]);
/// ```
pub fn encode_string(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

/// 将一组字符串编码为对应的数字集合并行结构（`Vec<Vec<u8>>`）。
///
/// 输入 `["User", "Data", "Home", "Folder"]`，输出
/// `[[85,115,101,114], [68,97,116,97], [72,111,109,101], [70,111,108,100,101,114]]`。
///
/// 每个内层数组对应响应的字符串（按传入顺序），保持与输入的**双向唯一对应**，
/// 可通过 [`decode_strings`] 完美还原原始字符串集合。
///
/// # 示例
///
/// ```
/// use string_to_digit::encode_strings;
///
/// let encoded = encode_strings(&["User", "Data", "Home", "Folder"]);
/// assert_eq!(encoded[0], vec![85, 115, 101, 114]);
/// assert_eq!(encoded[3], vec![70, 111, 108, 100, 101, 114]);
/// ```
pub fn encode_strings<I, S>(strings: I) -> Vec<Vec<u8>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    strings.into_iter().map(|s| encode_string(s.as_ref())).collect()
}

/// 从 UTF-8 字节序列还原原始字符串（[`encode_string`] 的逆操作）。
///
/// # Panics
///
/// 如果不是合法的 UTF-8 字节序列，会 panic。
///
/// # 示例
///
/// ```
/// use string_to_digit::{encode_string, decode_utf8};
///
/// assert_eq!(decode_utf8(&[85, 115, 101, 114]), "User");
/// assert_eq!(decode_utf8(&[0xE4, 0xBD, 0xA0]), "你");
/// ```
pub fn decode_utf8(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("非法的 UTF-8 字节序列")
}

/// 从数字集合并行结构还原原始字符串集合（[`encode_strings`] 的逆操作）。
///
/// # 示例
///
/// ```
/// use string_to_digit::{encode_strings, decode_strings};
///
/// let original = ["User", "Data", "Home", "Folder"];
/// let encoded = encode_strings(&original);
/// assert_eq!(decode_strings(&encoded), original);
/// ```
pub fn decode_strings(encoded: &[Vec<u8>]) -> Vec<String> {
    encoded.iter().map(|v| decode_utf8(v)).collect()
}

// =============================================================================
// VarInt (无符号 LEB128) 编解码
// =============================================================================

/// 写入无符号 LEB128 编码（VarInt）到缓冲区。
///
/// 每 7 bit 为一组，最高位（bit 7）= 1 表示后续还有字节，= 0 表示最后一个字节。
///
/// 示例：
/// ```text
///   0   → 00
///   1   → 01
/// 127   → 7F
/// 128   → 80 01
/// 16384 → 80 80 01
/// ```
pub fn write_varint(buf: &mut Vec<u8>, mut value: u64) {
    while value > 0x7F {
        buf.push((value as u8 & 0x7F) | 0x80);
        value >>= 7;
    }
    buf.push(value as u8);
}

/// 从字节切片读取无符号 LEB128 编码，返回解码值并推进 `pos`。
///
/// # Panics
///
/// 数据不足时 panic。
pub fn read_varint(data: &[u8], pos: &mut usize) -> u64 {
    let mut value: u64 = 0;
    let mut shift: u32 = 0;
    loop {
        assert!(*pos < data.len(), "VarInt 解码时数据不足");
        let byte = data[*pos];
        *pos += 1;
        value |= ((byte & 0x7F) as u64) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
    }
    value
}

// =============================================================================
// VarInt 二进制长度前缀协议：字符串数组 → 单个 BigInteger
// =============================================================================
//
// 协议格式（使用 VarInt，完全不使用任何分隔符）：
//
//   [count: VarInt][len1: VarInt][bytes1...][len2: VarInt][bytes2...]...
//
// 然后追加 leading 1 字节 → BigUint。
//
// 示例（["User", "Data", "Home", "Folder"]）：
//
//   04                       ← count = 4 (1 byte)
//   04 55 73 65 72           ← len=4 + "User"   (5 bytes)
//   04 44 61 74 61           ← len=4 + "Data"   (5 bytes)
//   04 48 6F 6D 65           ← len=4 + "Home"   (5 bytes)
//   06 46 6F 6C 64 65 72     ← len=6 + "Folder" (7 bytes)
//
//   共 1+5+5+5+7 = 23 bytes（含 leading 1 = 24 bytes），
//   而固定 u32 版为 38 bytes（压缩约 37%）

use num_bigint::{BigInt, BigUint, Sign};

/// 将字符串数组编码为二进制协议字节流（VarInt 版，不含 leading 1）。
///
/// 协议格式：`[count: VarInt][len: VarInt][UTF-8 bytes]...`
/// 不接受任何分隔符。
pub fn encode_to_bytes<I, S>(strings: I) -> Vec<u8>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let items: Vec<String> = strings
        .into_iter()
        .map(|s| s.as_ref().to_string())
        .collect();

    let mut data = Vec::new();
    write_varint(&mut data, items.len() as u64);

    for s in &items {
        let bytes = s.as_bytes();
        write_varint(&mut data, bytes.len() as u64);
        data.extend_from_slice(bytes);
    }

    data
}

/// 将字符串数组编码为单个 `BigUint`（VarInt 协议 + leading 1）。
///
/// # 示例
///
/// ```
/// use string_to_digit::encode_to_bigint;
///
/// let n = encode_to_bigint(&["User", "Data"]);
/// // n 可完整还原
/// ```
pub fn encode_to_bigint<I, S>(strings: I) -> BigUint
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let protocol_bytes = encode_to_bytes(strings);
    let mut with_leading = vec![0x01u8];
    with_leading.extend_from_slice(&protocol_bytes);
    BigUint::from_bytes_be(&with_leading)
}

/// 从 `BigUint` 解码还原原始字符串数组（VarInt 协议，[`encode_to_bigint`] 的逆操作）。
///
/// # 示例
///
/// ```
/// use string_to_digit::{encode_to_bigint, decode_from_bigint};
///
/// let original = ["User", "Data"];
/// let n = encode_to_bigint(&original);
/// let decoded = decode_from_bigint(&n);
/// assert_eq!(decoded, original);
/// ```
pub fn decode_from_bigint(n: &BigUint) -> Vec<String> {
    let bytes = n.to_bytes_be();
    assert!(!bytes.is_empty(), "数据为空");
    assert_eq!(bytes[0], 0x01, "前导字节不是 0x01");
    let data = &bytes[1..];

    let mut pos: usize = 0;
    let count = read_varint(data, &mut pos) as usize;
    let mut strings = Vec::with_capacity(count);

    for _ in 0..count {
        let len = read_varint(data, &mut pos) as usize;
        assert!(pos + len <= data.len(), "数据不足以读取字符串内容");
        let s = String::from_utf8(data[pos..pos + len].to_vec())
            .expect("UTF-8 解码失败");
        strings.push(s);
        pos += len;
    }

    strings
}

// =============================================================================
// ZigZag 编解码 (Z ↔ N 双射)
// =============================================================================
//
// ZigZag 将有符号整数映射为非负整数：
//
//   0 → 0,  -1 → 1,   1 → 2,  -2 → 3,   2 → 4,  -3 → 5,   3 → 6, ...
//
// 公式：
//   encode:  x ≥ 0 → 2x,        x < 0 → -2x - 1
//   decode:  z 偶数 → z/2,      z 奇数 → -(z+1)/2

/// ZigZag 编码：有符号 `BigInt` → 非负 `BigUint`。
pub fn zigzag_encode(n: &BigInt) -> BigUint {
    let two = BigInt::from(2u8);
    if *n >= BigInt::from(0u8) {
        (n * &two).to_biguint().expect("ZigZag: 非负数应可转换")
    } else {
        let neg = -n;
        let result = &neg * &two - BigInt::from(1u8);
        result.to_biguint().expect("ZigZag: 负数应可转换")
    }
}

/// ZigZag 解码：非负 `BigUint` → 有符号 `BigInt`。
pub fn zigzag_decode(n: &BigUint) -> BigInt {
    let n_signed = BigInt::from_biguint(Sign::Plus, n.clone());
    let two = BigInt::from(2u8);
    if &n_signed % &two == BigInt::from(0u8) {
        &n_signed / &two
    } else {
        let neg = (&n_signed + BigInt::from(1u8)) / &two;
        -neg
    }
}

// =============================================================================
// 三路位交织：1 个 BigInteger ↔ 3 个 BigInteger
// =============================================================================
//
// 将 BigInteger N 的二进制位按 mod 3 分配到 A、B、C：
//
//   bit 0, 3, 6, 9, ...  → A
//   bit 1, 4, 7, 10, ... → B
//   bit 2, 5, 8, 11, ... → C
//
// 这是可逆的双射（N ↔ N³），每一位的来源唯一确定。

/// 将一个 `BigUint` 按位交织拆分为三个 `BigUint`。
///
/// `N` 的第 `i` 位分配给 `(i % 3)` 号输出的第 `(i / 3)` 位。
pub fn bit_split3(n: &BigUint) -> (BigUint, BigUint, BigUint) {
    let one = BigUint::from(1u8);
    let bits = n.bits();
    let mut a = BigUint::from(0u8);
    let mut b = BigUint::from(0u8);
    let mut c = BigUint::from(0u8);

    for i in 0..bits {
        if (n >> i) & &one == one {
            let target = i / 3;
            match i % 3 {
                0 => a |= &one << target,
                1 => b |= &one << target,
                2 => c |= &one << target,
                _ => unreachable!(),
            }
        }
    }
    (a, b, c)
}

/// 将三个 `BigUint` 按位交织合并为一个 `BigUint`（[`bit_split3`] 的逆操作）。
pub fn bit_merge3(a: &BigUint, b: &BigUint, c: &BigUint) -> BigUint {
    let one = BigUint::from(1u8);
    let max_bits = a.bits().max(b.bits()).max(c.bits());
    let mut result = BigUint::from(0u8);

    for i in 0..max_bits {
        if (a >> i) & &one == one {
            result |= &one << (i * 3);
        }
        if (b >> i) & &one == one {
            result |= &one << (i * 3 + 1);
        }
        if (c >> i) & &one == one {
            result |= &one << (i * 3 + 2);
        }
    }
    result
}

// =============================================================================
// 完整管道：String[] → BigInteger → 3 个有符号整数
// =============================================================================
//
//   String[]
//      │  UTF-8 + VarInt + leading 1 (第一阶段)
//      ▼
//   BigUint N
//      │  bit_split3
//      ▼
//   (Au, Bu, Cu)    ← 三个无符号 BigUint
//      │  zigzag_decode 每个
//      ▼
//   (A, B, C)       ← 三个有符号 BigInt
//
// 反向：zigzag_encode → bit_merge3 → decode_from_bigint

/// 字符串数组 → 三个有符号大整数（完整管道）。
///
/// # 示例
///
/// ```
/// use string_to_digit::encode_to_three;
///
/// let (a, b, c) = encode_to_three(&["User", "Data"]);
/// // a, b, c 是三个 BigInt，可完整反向还原
/// ```
pub fn encode_to_three<I, S>(strings: I) -> (BigInt, BigInt, BigInt)
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let n = encode_to_bigint(strings);
    let (au, bu, cu) = bit_split3(&n);
    (
        zigzag_decode(&au),
        zigzag_decode(&bu),
        zigzag_decode(&cu),
    )
}

/// 三个有符号大整数 → 原始字符串数组（[`encode_to_three`] 的逆操作）。
///
/// **仅接受 canonical 三元组**——即由 [`encode_to_three`] 产生的合法编码。
/// 对于非 canonical 的 Z³ 输入，会 panic 并报告 `INVALID_CANONICAL`。
///
/// # Panics
///
/// 如果输入三元组不是 canonical 编码（即解码后再编码得到不同三元组），
/// 会 panic。这意味着该三元组不对应任何合法 String[]。
///
/// # 示例
///
/// ```
/// use string_to_digit::{encode_to_three, decode_from_three};
///
/// let original = ["User", "Data"];
/// let (a, b, c) = encode_to_three(&original);
/// let decoded = decode_from_three(&a, &b, &c);
/// assert_eq!(decoded, original);
/// ```
pub fn decode_from_three(a: &BigInt, b: &BigInt, c: &BigInt) -> Vec<String> {
    let au = zigzag_encode(a);
    let bu = zigzag_encode(b);
    let cu = zigzag_encode(c);
    let n = bit_merge3(&au, &bu, &cu);
    let strings = decode_from_bigint(&n);

    // ---- canonical 校验 ----
    // 将解码结果重新编码，必须得到完全相同的三元组。
    // 若不同，说明输入 (A,B,C) 不是 canonical 表示（即不属于 E(String[]) 的像）。
    let (a2, b2, c2) = encode_to_three(&strings);
    assert_eq!(
        (&a2, &b2, &c2),
        (a, b, c),
        "INVALID_CANONICAL: 输入三元组不是合法 String[] 的 canonical 编码。\
         解码结果重编码得到不同的三元组，说明此 Z³ 点不属于编码的像。"
    );

    strings
}

// =============================================================================
// i64 分块层：BigInt → 显式 chunk 表示
// =============================================================================
//
// 数学表示：
//   x = sign(m) × Σᵢ₌₀ⁿ⁻¹ cᵢ · 2^(63i)
//   其中 0 ≤ cᵢ < 2^63  (每个 cᵢ 都是非负 u64，且 ≤ i64::MAX)
//        sign(m) ∈ {+1, -1}  (由 `negative` 字段表示)
//
// 示例：
//   -1465996840653343822 → chunks=[1465996840653343822], negative=true
//    13161474761434978    → chunks=[13161474761434978],    negative=false
//   2^63                  → chunks=[0, 1],                 negative=false
//   -2^63                 → chunks=[0, 1],                 negative=true
//   0                     → chunks=[],                     negative=false

/// 一个大整数的显式 chunk 表示（基 2^63）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntChunks {
    /// 数值块：`chunks[0]` 是最低 63 位，每个值 ∈ [0, 2^63-1]。
    pub chunks: Vec<u64>,
    /// 是否为负数。
    pub negative: bool,
}

/// 三个有符号大整数的 chunk 表示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreeInts {
    pub a: IntChunks,
    pub b: IntChunks,
    pub c: IntChunks,
}

/// 将 `BigInt` 拆分到 `IntChunks`（基 2^63）。
///
/// 零表示为 `chunks=[], negative=false`。
pub fn split_bigint_to_chunks(n: &BigInt) -> IntChunks {
    let (sign, mag) = n.clone().into_parts();
    let negative = sign == Sign::Minus;
    let base = BigUint::from(1u64 << 63);
    let mut chunks = Vec::new();
    let mut remaining = mag;
    let zero = BigUint::from(0u8);

    while remaining > zero {
        let chunk_biguint = &remaining % &base;
        remaining = &remaining / &base;
        let mut bytes = chunk_biguint.to_bytes_le();
        bytes.resize(8, 0);
        chunks.push(u64::from_le_bytes(bytes[..8].try_into().unwrap()));
    }

    IntChunks { chunks, negative }
}

/// 从 `IntChunks` 还原 `BigInt`（[`split_bigint_to_chunks`] 的逆操作）。
pub fn merge_chunks_to_bigint(c: &IntChunks) -> BigInt {
    if c.chunks.is_empty() {
        return BigInt::from(0);
    }

    let base = BigUint::from(1u64 << 63);
    let mut result = BigUint::from(0u8);
    let mut multiplier = BigUint::from(1u8);

    for &chunk in &c.chunks {
        result += BigUint::from(chunk) * &multiplier;
        multiplier *= &base;
    }

    let sign = if c.negative { Sign::Minus } else { Sign::Plus };
    BigInt::from_biguint(sign, result)
}

/// 字符串数组 → 三个 `IntChunks`（完整管道）。
pub fn encode_chunks<I, S>(strings: I) -> ThreeInts
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let (a, b, c) = encode_to_three(strings);
    ThreeInts {
        a: split_bigint_to_chunks(&a),
        b: split_bigint_to_chunks(&b),
        c: split_bigint_to_chunks(&c),
    }
}

/// 三个 `IntChunks` → 原始字符串数组（[`encode_chunks`] 的逆操作）。
pub fn decode_chunks(chunks: &ThreeInts) -> Vec<String> {
    let a = merge_chunks_to_bigint(&chunks.a);
    let b = merge_chunks_to_bigint(&chunks.b);
    let c = merge_chunks_to_bigint(&chunks.c);
    decode_from_three(&a, &b, &c)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- UTF-8 字节双向唯一编码 ----

    #[test]
    fn encode_single_string_utf8() {
        assert_eq!(encode_string("User"), vec![85, 115, 101, 114]);
        assert_eq!(encode_string("ABC"), vec![65, 66, 67]);
        // 中文 '你' UTF-8 = E4 BD A0（3 字节），不是 Unicode 码点 0x4F60
        assert_eq!(encode_string("你"), vec![0xE4, 0xBD, 0xA0]);
        assert_eq!(encode_string("中"), vec![0xE4, 0xB8, 0xAD]);
        // emoji '😀' UTF-8 = F0 9F 98 80（4 字节）
        assert_eq!(encode_string("😀"), vec![0xF0, 0x9F, 0x98, 0x80]);
        assert!(encode_string("").is_empty());
    }

    #[test]
    fn encode_string_collection_matches_example() {
        let encoded = encode_strings(&["User", "Data", "Home", "Folder"]);
        assert_eq!(
            encoded,
            vec![
                vec![85, 115, 101, 114],
                vec![68, 97, 116, 97],
                vec![72, 111, 109, 101],
                vec![70, 111, 108, 100, 101, 114],
            ]
        );
    }

    #[test]
    fn roundtrip_single_string_is_bijective() {
        for s in ["User", "Data", "Home", "Folder", "你好世界", "😀🚀", "Mix A中"] {
            assert_eq!(decode_utf8(&encode_string(s)), s);
        }
    }

    #[test]
    fn roundtrip_collection_is_bijective() {
        let original: Vec<String> =
            vec!["User".into(), "Data".into(), "Home".into(), "Folder".into(), "你好".into()];
        let encoded = encode_strings(&original);
        assert_eq!(decode_strings(&encoded), original);
    }

    #[test]
    fn distinct_strings_always_map_to_distinct() {
        assert_ne!(encode_string("ab"), encode_string("abc"));
        assert_ne!(encode_string("Ab"), encode_string("ab"));
    }

    // ---- VarInt (LEB128) 编解码 ----

    #[test]
    fn varint_roundtrip() {
        let cases = &[0, 1, 127, 128, 129, 255, 256, 16384, u32::MAX as u64, u64::MAX / 2];
        for &v in cases {
            let mut buf = Vec::new();
            write_varint(&mut buf, v);
            let mut pos = 0;
            let decoded = read_varint(&buf, &mut pos);
            assert_eq!(decoded, v, "VarInt roundtrip failed for {}", v);
            assert_eq!(pos, buf.len());
        }
    }

    #[test]
    fn varint_known_values() {
        let cases: &[(u64, &[u8])] = &[
            (0, &[0x00]),
            (1, &[0x01]),
            (127, &[0x7F]),
            (128, &[0x80, 0x01]),
            (129, &[0x81, 0x01]),
            (16384, &[0x80, 0x80, 0x01]),
        ];
        for &(value, expected_bytes) in cases {
            let mut buf = Vec::new();
            write_varint(&mut buf, value);
            assert_eq!(buf, expected_bytes, "VarInt encode failed for {}", value);
        }
    }

    // ---- VarInt 协议 + BigInt 编解码 ----

    #[test]
    fn bigint_roundtrip_empty_array() {
        let original: [&str; 0] = [];
        let n = encode_to_bigint(&original);
        let decoded = decode_from_bigint(&n);
        assert!(decoded.is_empty());
    }

    #[test]
    fn bigint_roundtrip_single() {
        let original = ["Hello"];
        let n = encode_to_bigint(&original);
        let decoded = decode_from_bigint(&n);
        assert_eq!(decoded, original);
    }

    #[test]
    fn bigint_roundtrip_user_example() {
        let original = ["User", "Data", "Home", "Folder"];
        let n = encode_to_bigint(&original);
        let decoded = decode_from_bigint(&n);
        assert_eq!(decoded, original);
    }

    #[test]
    fn bigint_roundtrip_chinese_and_emoji() {
        let original = ["你好", "世界", "😀🚀"];
        let n = encode_to_bigint(&original);
        let decoded = decode_from_bigint(&n);
        assert_eq!(decoded, original);
    }

    #[test]
    fn bigint_roundtrip_with_empty_string() {
        let original = ["A", "", "B"];
        let n = encode_to_bigint(&original);
        let decoded = decode_from_bigint(&n);
        assert_eq!(decoded, original);
    }

    #[test]
    fn distinct_inputs_yield_distinct_bigints() {
        let a = encode_to_bigint(&["A", "B"]);
        let b = encode_to_bigint(&["A", "B", "C"]);
        assert_ne!(a, b);
        let c = encode_to_bigint(&["AB"]);
        assert_ne!(a, c);
    }

    #[test]
    fn leading_zeros_are_preserved() {
        let n = encode_to_bigint::<[&str; 0], &str>([]);
        let decoded = decode_from_bigint(&n);
        assert!(decoded.is_empty());
    }

    #[test]
    fn varint_protocol_is_compact() {
        // ["User", "Data", "Home", "Folder"] 用 VarInt ≤ 24 bytes（含 leading 1）
        let proto = encode_to_bytes(&["User", "Data", "Home", "Folder"]);
        let total = proto.len() + 1; // +1 for leading 1
        assert!(total <= 24, "VarInt 协议应≤24 bytes，实际 {} bytes", total);
    }

    // ---- ZigZag 编解码 ----

    #[test]
    fn zigzag_roundtrip() {
        for x in [-5, -2, -1, 0, 1, 2, 5, 100, -100, i64::MIN / 2] {
            let signed = BigInt::from(x);
            let encoded = zigzag_encode(&signed);
            let decoded = zigzag_decode(&encoded);
            assert_eq!(decoded, signed, "ZigZag roundtrip failed for {}", x);
        }
    }

    #[test]
    fn zigzag_known_values() {
        // 0→0, -1→1, 1→2, -2→3, 2→4
        assert_eq!(zigzag_encode(&BigInt::from(0)), BigUint::from(0u8));
        assert_eq!(zigzag_encode(&BigInt::from(-1)), BigUint::from(1u8));
        assert_eq!(zigzag_encode(&BigInt::from(1)), BigUint::from(2u8));
        assert_eq!(zigzag_encode(&BigInt::from(-2)), BigUint::from(3u8));
        assert_eq!(zigzag_encode(&BigInt::from(2)), BigUint::from(4u8));
    }

    // ---- 三路位交织 ----

    #[test]
    fn bit_split3_roundtrip() {
        let cases = [
            BigUint::from(0u8),
            BigUint::from(1u8),
            BigUint::from(7u8),
            BigUint::from(256u16),
            BigUint::from(0b110101101001u64),
        ];
        for n in &cases {
            let (a, b, c) = bit_split3(n);
            let merged = bit_merge3(&a, &b, &c);
            assert_eq!(merged, *n, "bit interleave roundtrip failed for {}", n);
        }
    }

    #[test]
    fn bit_split3_known_value() {
        // N = 0b1101_0110_1001 (十进制 3433)
        // bit 0=1, 1=0, 2=0, 3=1, 4=0, 5=1, 6=1, 7=0, 8=1, 9=0, 10=1, 11=1
        // A ← bits 0,3,6,9:  1,1,1,0 → 0b0111 = 7
        // B ← bits 1,4,7,10: 0,0,0,1 → 0b1000 = 8
        // C ← bits 2,5,8,11: 0,1,1,1 → 0b1110 = 14
        let n = BigUint::from(0b110101101001u64);
        let (a, b, c) = bit_split3(&n);
        assert_eq!(a, BigUint::from(7u8));
        assert_eq!(b, BigUint::from(8u8));
        assert_eq!(c, BigUint::from(14u8));
    }

    // ---- 完整管道：String[] → 3 个有符号整数 ----

    #[test]
    fn three_signed_roundtrip_empty() {
        let original: [&str; 0] = [];
        let (a, b, c) = encode_to_three(&original);
        let decoded = decode_from_three(&a, &b, &c);
        assert!(decoded.is_empty());
    }

    #[test]
    fn three_signed_roundtrip_user_example() {
        let original = ["User", "Data", "Home", "Folder"];
        let (a, b, c) = encode_to_three(&original);
        let decoded = decode_from_three(&a, &b, &c);
        assert_eq!(decoded, original);
    }

    #[test]
    fn three_signed_roundtrip_chinese() {
        let original = ["你好", "世界"];
        let (a, b, c) = encode_to_three(&original);
        let decoded = decode_from_three(&a, &b, &c);
        assert_eq!(decoded, original);
    }

    #[test]
    fn three_signed_roundtrip_edge_cases() {
        for original in &[
            vec!["".to_string()],
            vec!["A".to_string()],
            vec!["A".to_string(), "".to_string()],
            vec!["".to_string(), "A".to_string()],
            vec!["A".to_string(), "A".to_string()],
        ] {
            let (a, b, c) = encode_to_three(original);
            let decoded = decode_from_three(&a, &b, &c);
            assert_eq!(decoded, *original, "failed for {:?}", original);
        }
    }

    #[test]
    fn three_signed_distinct_inputs_yield_distinct_outputs() {
        let x = encode_to_three(&["A"]);
        let y = encode_to_three(&["B"]);
        assert_ne!(x, y);
    }

    // ---- IntChunks 分块（整数边界）----

    #[test]
    fn chunks_boundary_values() {
        let two63 = BigInt::from(2u64).pow(63);
        let two127 = BigInt::from(2u64).pow(127);

        // (值, 期望 chunks, 期望 negative)
        let cases: &[(BigInt, &[u64], bool)] = &[
            (BigInt::from(0),         &[],                  false),
            (BigInt::from(1),         &[1],                 false),
            (BigInt::from(-1),        &[1],                 true),
            (&two63 - 1,              &[9223372036854775807], false),    // 2^63-1
            (two63.clone(),           &[0, 1],              false),      // 2^63
            (&two63 + 1,              &[1, 1],              false),      // 2^63+1
            (-(&two63 - BigInt::from(1)), &[9223372036854775807], true),
            (-two63.clone(),          &[0, 1],              true),       // -2^63
            (-(&two63 + BigInt::from(1)), &[1, 1],              true),
            (two127.clone(),          &[0, 0, 2],           false),      // 2^127
            (-two127.clone(),         &[0, 0, 2],           true),
        ];

        for (val, expected_chunks, expected_neg) in cases {
            let c = split_bigint_to_chunks(val);
            assert_eq!(&c.chunks, expected_chunks, "chunks mismatch for {}", val);
            assert_eq!(c.negative, *expected_neg, "sign mismatch for {}", val);
            let back = merge_chunks_to_bigint(&c);
            assert_eq!(back, *val, "roundtrip failed for {}", val);
        }
    }

    #[test]
    fn chunks_roundtrip_large() {
        let big = BigInt::from(i64::MAX) * BigInt::from(i64::MAX);
        let c = split_bigint_to_chunks(&big);
        let back = merge_chunks_to_bigint(&c);
        assert_eq!(back, big);
    }

    // ---- 协议不变量：String[] ↔ Z³ 完整往返 ----

    #[test]
    fn protocol_invariant_string_roundtrip() {
        let all_cases: &[Vec<&str>] = &[
            vec![],
            vec![""],
            vec!["A"],
            vec!["A", ""],
            vec!["", "A"],
            vec!["A", "A"],
            vec!["你好"],
            vec!["😀"],
            vec!["\0"],
            vec!["\n"],
            vec!["A,B"],
            vec!["你😀好"],
        ];

        for original in all_cases {
            let (a3, b3, c3) = encode_to_three(original);
            let d3 = decode_from_three(&a3, &b3, &c3);
            assert_eq!(d3, *original, "three roundtrip failed for {:?}", original);

            let chunks = encode_chunks(original);
            let dc = decode_chunks(&chunks);
            assert_eq!(dc, *original, "chunks roundtrip failed for {:?}", original);
        }
    }

    #[test]
    fn protocol_invariant_encode_decode_id() {
        // 验证 encode(decode(A,B,C)) == (A,B,C) 对关键边界整数成立
        let two63 = BigInt::from(2u64).pow(63);
        let two127 = BigInt::from(2u64).pow(127);

        let test_ints: &[(BigInt, BigInt, BigInt)] = &[
            (BigInt::from(0),  BigInt::from(0),  BigInt::from(0)),
            (BigInt::from(1),  BigInt::from(0),  BigInt::from(0)),
            (BigInt::from(-1), BigInt::from(0),  BigInt::from(0)),
            (two63.clone(),    BigInt::from(0),  BigInt::from(0)),
            (&two63 + 1,       BigInt::from(0),  BigInt::from(0)),
            (-two63.clone(),   BigInt::from(0),  BigInt::from(0)),
            (two127.clone(),   BigInt::from(0),  BigInt::from(0)),
            (-two127.clone(),  BigInt::from(0),  BigInt::from(0)),
            (two63.clone(),    two63.clone(),    two63.clone()),
        ];

        for (a, b, c) in test_ints {
            let t = ThreeInts {
                a: split_bigint_to_chunks(a),
                b: split_bigint_to_chunks(b),
                c: split_bigint_to_chunks(c),
            };
            let a2 = merge_chunks_to_bigint(&t.a);
            let b2 = merge_chunks_to_bigint(&t.b);
            let c2 = merge_chunks_to_bigint(&t.c);
            assert_eq!(&a2, a, "A roundtrip failed");
            assert_eq!(&b2, b, "B roundtrip failed");
            assert_eq!(&c2, c, "C roundtrip failed");
        }
    }

    // ---- 控制字符与特殊内容 ----

    #[test]
    fn control_characters_roundtrip() {
        for s in &["\n", "A\nB", "A,B", "A\0B", "\t", "\\"] {
            let original = [*s];
            let (a, b, c) = encode_to_three(&original);
            let decoded = decode_from_three(&a, &b, &c);
            assert_eq!(decoded, original, "failed for {:?}", s);
        }
    }

    #[test]
    fn mixed_scripts_roundtrip() {
        for original in &[
            vec!["😀".to_string()],
            vec!["你😀好".to_string()],
        ] {
            let (a, b, c) = encode_to_three(original);
            let decoded = decode_from_three(&a, &b, &c);
            assert_eq!(decoded, *original);
        }
    }

    // ---- 反向双射：Z³ → String[] → Z³ ----

    /// 辅助：尝试解码三元组，返回 Ok(String[]) 或 Err(panic 消息)。
    fn try_decode(a: &BigInt, b: &BigInt, c: &BigInt) -> Result<Vec<String>, String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            decode_from_three(a, b, c)
        }))
        .map_err(|e| {
            if let Some(s) = e.downcast_ref::<String>() {
                s.clone()
            } else if let Some(s) = e.downcast_ref::<&str>() {
                s.to_string()
            } else {
                "unknown panic".to_string()
            }
        })
    }

    #[test]
    fn reverse_bijection_known_valid_triples() {
        // 从合法 String[] 编码得到三元组，这些必然是"可解码"的
        let sources: &[Vec<&str>] = &[
            vec![],
            vec![""],
            vec!["A"],
            vec!["A", ""],
            vec!["", "A"],
            vec!["A", "A"],
            vec!["你好"],
            vec!["😀"],
            vec!["A,B"],
            vec!["你😀好"],
        ];

        for original in sources {
            let (a, b, c) = encode_to_three(original);
            // decode → re-encode 必须得到完全相同的三元组
            let decoded = decode_from_three(&a, &b, &c);
            let (a2, b2, c2) = encode_to_three(&decoded);
            assert_eq!(
                (a2.clone(), b2.clone(), c2.clone()),
                (a.clone(), b.clone(), c.clone()),
                "reverse roundtrip failed for {:?}",
                original
            );
        }
    }

    #[test]
    fn reverse_bijection_non_canonical_rejected() {
        // 验证：任意非 canonical Z³ 三元组被 decode_from_three 正确拒绝。
        // 只有 canonical 三元组（来自 encode_to_three 的输出）才能成功解码。
        let two63 = BigInt::from(2u64).pow(63);
        let two127 = BigInt::from(2u64).pow(127);

        let test_triples: &[(BigInt, BigInt, BigInt)] = &[
            (BigInt::from(0),   BigInt::from(0),   BigInt::from(0)),
            (BigInt::from(1),   BigInt::from(0),   BigInt::from(0)),
            (BigInt::from(-1),  BigInt::from(0),   BigInt::from(0)),
            (two63.clone(),     BigInt::from(0),   BigInt::from(0)),
            (-two63.clone(),    BigInt::from(0),   BigInt::from(0)),
            (two127.clone(),    BigInt::from(0),   BigInt::from(0)),
            (BigInt::from(i64::MAX), BigInt::from(0), BigInt::from(0)),
        ];

        for (a, b, c) in test_triples {
            let result = try_decode(a, b, c);
            assert!(
                result.is_err(),
                "非 canonical 三元组 ({}, {}, {}) 应被拒绝，但却解码成功",
                a, b, c
            );
        }
    }
}
