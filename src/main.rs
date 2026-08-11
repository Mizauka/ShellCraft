//! 字符串转数字集合 —— 压力测试 & 协议不变量验证
//!
//! 完整可逆编码管道：
//!   String[] → UTF-8 → VarInt → BigUint → bit_split3 → ZigZag → Z³ → IntChunks

use sha2::{Digest, Sha256};
use string_to_digit::{
    decode_chunks, decode_from_three, encode_chunks, encode_to_bigint, encode_to_three,
};

fn main() {
    // =========================================================================
    // 测试一：超大 ASCII 输入（明显超越 i64）
    // =========================================================================
    println!("╔══════════════════════════════════════════════════════╗");
    println!("║  测试一：超大 ASCII 输入（远超 i64 范围）            ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    let ascii_input: [&str; 7] = [
        &"UserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUserUser",
        &"DataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataDataData",
        &"HomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHomeHome",
        &"FolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolder",
        &"FolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolder",
        &"FolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolder",
        &"FolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolderFolder",
    ];
    run_pressure_test("ASCII 超大输入", &ascii_input.iter().map(|s| s.to_string()).collect::<Vec<_>>());

    // =========================================================================
    // 测试二：超大多字节输入（中文 + Emoji）
    // =========================================================================
    println!("\n\n╔══════════════════════════════════════════════════════╗");
    println!("║  测试二：超大 Emoji 输入（多字节 UTF-8）             ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    let emoji_input: Vec<String> = vec![
        "😀😃😄😁😆😅🤣😂".repeat(40),
        "你😀好世界🌍🚀".repeat(60),
        "🎉🎊🎈🎁".repeat(100),
        "数据编码测试".repeat(80),
        "你😀好".repeat(120),
    ];
    run_pressure_test("Emoji 超大输入", &emoji_input);

    // =========================================================================
    // 测试三：结构完整性（["A","A"] ≠ ["AA"]，顺序 ≠ 反转）
    // =========================================================================
    println!("\n\n╔══════════════════════════════════════════════════════╗");
    println!("║  测试三：结构完整性                                  ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    let structural_tests: &[(&str, &[&str])] = &[
        ("[\"AA\"]            ", &["AA"]),
        ("[\"A\",\"A\"]       ", &["A", "A"]),
        ("[\"AB\"]            ", &["AB"]),
        ("[\"A\",\"B\"]       ", &["A", "B"]),
        ("[\"B\",\"A\"]       ", &["B", "A"]),
        ("[\"FolderFolder\"]  ", &["FolderFolder"]),
        ("[\"Folder\",\"Folder\"]", &["Folder", "Folder"]),
        ("[\"你😀\"]          ", &["你😀"]),
        ("[\"你\",\"😀\"]     ", &["你", "😀"]),
    ];

    let mut all_triples = Vec::new();
    println!("  {:22} {:>12} {:>12} {:>12}  还原", "输入", "A bits", "B bits", "C bits");
    println!("  {:-<70}", "");

    for (label, arr) in structural_tests {
        let (a, b, c) = encode_to_three(*arr);
        let d = decode_from_three(&a, &b, &c);
        let ok = arr.to_vec() == d;
        all_triples.push((a.clone(), b.clone(), c.clone()));
        println!(
            "  {:22} {:>12} {:>12} {:>12}  {}",
            label,
            a.bits(),
            b.bits(),
            c.bits(),
            if ok { "✓" } else { "✗" }
        );
    }

    // 验证所有三元组互不相同（无碰撞）
    let distinct: std::collections::HashSet<_> = all_triples.iter().collect();
    println!(
        "\n  碰撞检查: {}/{} 组互不相同  {}",
        distinct.len(),
        all_triples.len(),
        if distinct.len() == all_triples.len() { "✓" } else { "✗ 碰撞!" }
    );

    // =========================================================================
    // 测试四：反向双射（Z³ → String[] → Z³）
    // =========================================================================
    println!("\n\n╔══════════════════════════════════════════════════════╗");
    println!("║  测试四：反向双射  Z³ → String[] → Z³                ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    use num_bigint::BigInt;
    let two63 = BigInt::from(2u64).pow(63);
    let two127 = BigInt::from(2u64).pow(127);
    let two1024 = BigInt::from(2u64).pow(1024);

    let reverse_cases: &[(&str, BigInt, BigInt, BigInt)] = &[
        ("(0,0,0)         ", BigInt::from(0),   BigInt::from(0),   BigInt::from(0)),
        ("(1,0,0)         ", BigInt::from(1),   BigInt::from(0),   BigInt::from(0)),
        ("(-1,0,0)        ", BigInt::from(-1),  BigInt::from(0),   BigInt::from(0)),
        ("(0,-1,0)        ", BigInt::from(0),   BigInt::from(-1),  BigInt::from(0)),
        ("(0,0,-1)        ", BigInt::from(0),   BigInt::from(0),   BigInt::from(-1)),
        ("(1,-1,1)        ", BigInt::from(1),   BigInt::from(-1),  BigInt::from(1)),
        ("(-123456,789,-42)", BigInt::from(-123456), BigInt::from(789), BigInt::from(-42)),
        ("(i64::MAX,*3)   ", BigInt::from(i64::MAX), BigInt::from(i64::MAX), BigInt::from(i64::MAX)),
        ("(i64::MIN,*3)   ", BigInt::from(i64::MIN), BigInt::from(i64::MIN), BigInt::from(i64::MIN)),
        ("(MIN,0,MAX)     ", BigInt::from(i64::MIN), BigInt::from(0),  BigInt::from(i64::MAX)),
        ("(2^63,0,0)      ", two63.clone(),    BigInt::from(0),  BigInt::from(0)),
        ("(-2^63,0,0)     ", -two63.clone(),   BigInt::from(0),  BigInt::from(0)),
        ("(2^127,0,0)     ", two127.clone(),   BigInt::from(0),  BigInt::from(0)),
        ("(-2^127,0,0)    ", -two127.clone(),  BigInt::from(0),  BigInt::from(0)),
        ("(2^1024,0,0)    ", two1024.clone(),  BigInt::from(0),  BigInt::from(0)),
        ("(-2^1024,0,0)   ", -two1024.clone(), BigInt::from(0),  BigInt::from(0)),
    ];

    println!("  {:22} {:>6} {:>12}  状态", "输入三元组", "结果", "N bits");
    println!("  {:-<52}", "");

    let mut canonical = 0;
    let mut rejected = 0;
    for (label, a, b, c) in reverse_cases {
        match try_decode_z3(a, b, c) {
            Ok(decoded) => {
                let n = string_to_digit::bit_merge3(
                    &string_to_digit::zigzag_encode(a),
                    &string_to_digit::zigzag_encode(b),
                    &string_to_digit::zigzag_encode(c),
                );
                println!("  {:22} {:>6} {:>12}  canonical ✓", label, format!("[{}]", decoded.len()), n.bits());
                canonical += 1;
            }
            Err(_) => {
                println!("  {:22} {:>6} {:>12}  非 canonical", label, "—", "—");
                rejected += 1;
            }
        }
    }
    println!("\n  canonical: {} / 非 canonical(已拒绝): {} / 总计: {}", canonical, rejected, canonical + rejected);

    // =========================================================================
    // 测试五：路径 ←→ 三整数坐标
    // =========================================================================
    println!("\n\n╔══════════════════════════════════════════════════════╗");
    println!("║  测试五：文件路径 ↔ 三整数坐标                      ║");
    println!("╚══════════════════════════════════════════════════════╝\n");

    use string_to_digit::path::{components_to_linux, components_to_windows, encode_path, split_path};

    let test_paths = [
        "/home/user/docs/1.txt",
        "/var/log/syslog",
        "/tmp",
        "/",
    ];

    println!("  {:30} {:>10} {:>10} {:>10}", "路径", "A bits", "B bits", "C bits");
    println!("  {:-<65}", "");
    for &p in &test_paths {
        let (a, b, c) = encode_path(p);
        let components = string_to_digit::path::decode_components(&a, &b, &c);
        let rendered = components_to_linux(&components);
        let ok = if rendered == p { "✓" } else { "✗" };
        println!("  {:30} {:>10} {:>10} {:>10}  {}",
                 p, a.bits().max(1), b.bits().max(1), c.bits().max(1), ok);
    }

    // Windows 路径演示
    println!("\n  --- Windows 路径（组件数组存储，盘符是小写首组件） ---");
    println!("  {:30} {:>10} {:>10} {:>10}", "组件数组", "A bits", "B bits", "C bits");
    println!("  {:-<65}", "");
    for comps in [
        vec!["c", "Users", "user"],
        vec!["d", "data", "files"],
        vec!["c"],
    ] {
        let (a, b, c) = encode_to_three(&comps);
        let decoded = decode_from_three(&a, &b, &c);
        let rendered = components_to_windows(&decoded);
        println!("  {:30} {:>10} {:>10} {:>10}  → {}",
                 format!("{:?}", comps),
                 a.bits().max(1), b.bits().max(1), c.bits().max(1),
                 rendered);
    }

    // 坐标导航演示
    println!("\n  --- 坐标导航演示（/tp A B C） ---");
    let (a, b, c) = encode_path("/home/user/folder/1/2");
    println!("  /tp {} {} {}", a, b, c);
    let components = string_to_digit::path::decode_components(&a, &b, &c);
    println!("  → 组件: {:?}", components);
    println!("  → Linux: {}", components_to_linux(&components));
}

// =============================================================================
// 压力测试框架
// =============================================================================

fn run_pressure_test(label: &str, strings: &[String]) {
    // ----- 输入摘要 -----
    let total_utf8: usize = strings.iter().map(|s| s.len()).sum();
    let max_len = strings.iter().map(|s| s.len()).max().unwrap_or(0);
    println!("  [{}]", label);
    println!("┌─ 输入摘要");
    println!("│  字符串数量 : {}", strings.len());
    println!("│  总字节数   : {}", total_utf8);
    println!("│  最大长度   : {}", max_len);

    // ----- 协议层 -----
    let big = encode_to_bigint(strings);
    let proto = string_to_digit::encode_to_bytes(strings);
    println!("├─ 协议层");
    println!("│  VarInt 协议: {} bytes", proto.len());
    println!("│  + leading 1: {} bytes", proto.len() + 1);
    println!("│  BigUint N  : {} bits ({} bytes)", big.bits(), (big.bits() as f64 / 8.0).ceil() as u64);

    // ----- 三整数 -----
    let (a, b, c) = encode_to_three(strings);
    let chunks = encode_chunks(strings);
    println!("├─ 三整数 (ZigZag 解码后)");

    print_int_summary("A", &a, &chunks.a);
    print_int_summary("B", &b, &chunks.b);
    print_int_summary("C", &c, &chunks.c);

    // ----- SHA-256 校验 -----
    let orig_hash = sha256_of_strings(strings);
    let decoded = decode_chunks(&chunks);
    let dec_hash = sha256_of_strings(&decoded);
    println!("├─ SHA-256 校验");
    println!("│  原始: {}", hex8(&orig_hash));
    println!("│  还原: {}", hex8(&dec_hash));
    println!("│  匹配: {}", if orig_hash == dec_hash { "✓" } else { "✗ 不匹配!" });

    // ----- 反向验证 -----
    let d3 = decode_from_three(&a, &b, &c);
    let expected: Vec<String> = strings.to_vec();
    let dc_ok = decoded == expected;
    let d3_ok = d3 == expected;

    println!("└─ 反向验证");
    println!("    chunks → String[]: {}", if dc_ok { "✓" } else { "✗" });
    println!("    three  → String[]: {}", if d3_ok { "✓" } else { "✗" });
    println!("    全部一致: {}", if dc_ok && d3_ok && orig_hash == dec_hash { "✓ PASS" } else { "✗ FAIL" });
}

fn print_int_summary(name: &str, val: &num_bigint::BigInt, ch: &string_to_digit::IntChunks) {
    let sign_str = if ch.negative { "-" } else { "+" };
    println!(
        "│  {}: {}bits  sign={}  chunks={}",
        name,
        val.bits().max(1),
        sign_str,
        ch.chunks.len(),
    );
    // 打印前 3 个和后 3 个 chunk
    if ch.chunks.len() <= 6 {
        println!("│     chunks = {:?}", ch.chunks);
    } else {
        println!(
            "│     chunks = [{:?} ... {:?}]",
            &ch.chunks[..3],
            &ch.chunks[ch.chunks.len() - 3..]
        );
    }
}

fn sha256_of_strings(strings: &[String]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    // 将整个数组序列化：先写数量 (u32 LE)，再逐字符串写长度+内容
    hasher.update(&(strings.len() as u32).to_le_bytes());
    for s in strings {
        let b = s.as_bytes();
        hasher.update(&(b.len() as u32).to_le_bytes());
        hasher.update(b);
    }
    hasher.finalize().to_vec()
}

fn hex8(data: &[u8]) -> String {
    data.iter().map(|b| format!("{:02x}", b)).take(8).collect::<Vec<_>>().join("")
}

/// 尝试解码 Z³ → String[]，捕获 panic。
fn try_decode_z3(
    a: &num_bigint::BigInt,
    b: &num_bigint::BigInt,
    c: &num_bigint::BigInt,
) -> Result<Vec<String>, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        string_to_digit::decode_from_three(a, b, c)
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
