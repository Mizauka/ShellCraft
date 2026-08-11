//! 文件路径 ↔ 三整数坐标 编码模块
//!
//! 核心设计：
//! - 文件路径被拆分为组件数组 `Vec<String>`（目录名、文件名等）
//! - 组件数组通过现有管道编码为三个有符号整数（坐标）
//! - 解码同理：三整数 → 组件数组 → 渲染为具体路径
//!
//! 平台差异（编码层统一，渲染层分离）：
//!
//! **Linux** — `/` 是隐式存在的根，所有组件数组都被视为绝对路径：
//!   `["home","user","1.txt"]`  →  `/home/user/1.txt`
//!   `["1.txt"]`                →  `/1.txt`
//!   `[]`                       →  `/`（根目录）
//!
//! **Windows** — 盘符被视为普通的第一个组件，不自动补盘符：
//!   `["c","Users","user"]`  →  `C:\Users\user`
//!   `["Users","user"]`      →  **错误**：缺少盘符，无法定位
//!
//! 编码流程：
//!   "/home/user/folder/1/2"
//!     → split → ["home","user","folder","1","2"]
//!     → encode_to_three → (A, B, C)

use crate::{decode_from_three, encode_to_three};
use num_bigint::BigInt;

/// 将路径字符串拆分为组件数组（平台无关的内部表示）。
///
/// - 统一使用 `/` 或 `\` 作为分隔符
/// - Windows 盘符（如 `C:`）被视为普通组件并转为小写
/// - Linux 下前导 `/` 被剥离（根目录 implicit）
/// - 空路径 `""` 或 `"/"` → 空数组 `[]`
///
/// # 示例
///
/// ```
/// use string_to_digit::path::split_path;
///
/// assert_eq!(split_path("/home/user/folder"), vec!["home","user","folder"]);
/// assert_eq!(split_path("C:\\Users\\user"), vec!["c","Users","user"]);
/// assert_eq!(split_path("/"), Vec::<String>::new());
/// ```
pub fn split_path(path: &str) -> Vec<String> {
    if path.is_empty() || path == "/" || path == "\\" {
        return Vec::new();
    }

    // 统一分隔符：将 `\` 替换为 `/`
    let normalized = path.replace('\\', "/");

    // 去除前导 /
    let trimmed = normalized.trim_start_matches('/');

    if trimmed.is_empty() {
        return Vec::new();
    }

    // 按 `/` 拆分，过滤空段（处理连续 `/` 如 `//`）
    let mut components: Vec<String> = trimmed
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    // Windows 盘符转为小写（单字母后跟可选 `:`）
    if let Some(first) = components.first() {
        let lower = first.to_lowercase();
        // 匹配 "c" 或 "c:" 形式
        if lower.len() == 1 && lower.as_bytes()[0].is_ascii_alphabetic() {
            components[0] = lower;
        } else if lower.len() == 2
            && lower.as_bytes()[0].is_ascii_alphabetic()
            && lower.as_bytes()[1] == b':'
        {
            // "c:" → "c"
            components[0] = lower[..1].to_string();
        }
    }

    components
}

/// 将组件数组渲染为当前操作系统的实际路径。
///
/// - Linux/macOS：用 `/` 连接，前导 `/` 表示绝对路径
/// - Windows：首组件若是单字母 → 视为盘符，`C:\...`；否则报错（无盘符）
pub fn components_to_path(components: &[String]) -> String {
    if cfg!(target_os = "windows") {
        components_to_windows(components)
    } else {
        components_to_linux(components)
    }
}

/// 将组件数组渲染为 Linux 绝对路径。
///
/// 根目录 `/` 是隐式的——空数组 → `"/"`，`["1.txt"]` → `"/1.txt"`。
pub fn components_to_linux(components: &[String]) -> String {
    if components.is_empty() {
        return "/".to_string();
    }
    format!("/{}", components.join("/"))
}

/// 将组件数组渲染为 Windows 绝对路径。
///
/// 首个组件必须是单字母盘符（如 `"c"`），否则返回错误信息。
/// 盘符自动转为大写并追加 `:\`。
pub fn components_to_windows(components: &[String]) -> String {
    assert!(
        !components.is_empty(),
        "Windows 路径缺少盘符：空组件数组无法渲染"
    );

    let drive = &components[0];
    assert!(
        drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic(),
        "Windows 路径首组件必须是单字母盘符，得到: {:?}",
        drive
    );

    let drive_upper = drive.to_uppercase();
    if components.len() == 1 {
        format!("{}:\\", drive_upper)
    } else {
        format!("{}:\\{}", drive_upper, components[1..].join("\\"))
    }
}

/// 将路径字符串编码为三个有符号整数。
///
/// `/home/user` → split → `["home","user"]` → encode_to_three → (A, B, C)
pub fn encode_path(path: &str) -> (BigInt, BigInt, BigInt) {
    let components = split_path(path);
    encode_to_three(&components)
}

/// 从三个有符号整数解码为路径字符串（当前 OS 格式）。
pub fn decode_path(a: &BigInt, b: &BigInt, c: &BigInt) -> String {
    let components = decode_from_three(a, b, c);
    components_to_path(&components)
}

/// 从三个有符号整数解码为组件数组（内部表示）。
pub fn decode_components(a: &BigInt, b: &BigInt, c: &BigInt) -> Vec<String> {
    decode_from_three(a, b, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- split_path ----

    #[test]
    fn split_linux_absolute() {
        assert_eq!(split_path("/home/user/folder"), vec!["home", "user", "folder"]);
        assert_eq!(split_path("/1.txt"), vec!["1.txt"]);
        assert_eq!(split_path("/"), Vec::<String>::new());
        assert_eq!(split_path(""), Vec::<String>::new());
    }

    #[test]
    fn split_windows_absolute() {
        assert_eq!(split_path("C:\\Users\\user"), vec!["c", "Users", "user"]);
        assert_eq!(split_path("D:\\data\\file.txt"), vec!["d", "data", "file.txt"]);
        assert_eq!(split_path("c:\\"), vec!["c"]);
    }

    #[test]
    fn split_windows_forward_slash() {
        assert_eq!(split_path("C:/Users/user"), vec!["c", "Users", "user"]);
    }

    #[test]
    fn split_windows_no_drive_is_just_components() {
        // Windows 上不带盘符的路径——内部存储为普通组件，
        // 渲染时才会报错
        assert_eq!(split_path("Users\\user\\data"), vec!["Users", "user", "data"]);
    }

    // ---- components_to_linux ----

    #[test]
    fn linux_render_root() {
        assert_eq!(components_to_linux(&[]), "/");
    }

    #[test]
    fn linux_render_single() {
        assert_eq!(components_to_linux(&["1.txt".into()]), "/1.txt");
    }

    #[test]
    fn linux_render_nested() {
        assert_eq!(
            components_to_linux(&["home".into(), "user".into(), "folder".into()]),
            "/home/user/folder"
        );
    }

    // ---- components_to_windows ----

    #[test]
    fn windows_render_drive_only() {
        assert_eq!(components_to_windows(&["c".into()]), "C:\\");
    }

    #[test]
    fn windows_render_full() {
        assert_eq!(
            components_to_windows(&["c".into(), "Users".into(), "user".into()]),
            "C:\\Users\\user"
        );
    }

    #[test]
    #[should_panic(expected = "Windows 路径首组件必须是单字母盘符")]
    fn windows_render_no_drive_panics() {
        components_to_windows(&["Users".into(), "user".into()]);
    }

    #[test]
    #[should_panic(expected = "Windows 路径缺少盘符")]
    fn windows_render_empty_panics() {
        components_to_windows(&[]);
    }

    // ---- 完整往返 ----

    #[test]
    fn roundtrip_linux_paths() {
        let paths = [
            "/",
            "/1.txt",
            "/home/user",
            "/home/user/folder/1/2",
            "/var/log/syslog",
        ];
        for &p in &paths {
            let (a, b, c) = encode_path(p);
            let decoded = decode_from_three(&a, &b, &c);
            let rendered = components_to_linux(&decoded);
            assert_eq!(rendered, p, "roundtrip failed for {}", p);
        }
    }

    #[test]
    fn roundtrip_windows_paths() {
        let paths = [
            ("C:\\", vec!["c"]),
            ("D:\\data\\file.txt", vec!["d", "data", "file.txt"]),
            ("C:\\Users\\user\\docs", vec!["c", "Users", "user", "docs"]),
        ];
        for (expected, components) in &paths {
            let (a, b, c) = encode_to_three(components);
            let decoded = decode_from_three(&a, &b, &c);
            let rendered = components_to_windows(&decoded);
            assert_eq!(&rendered, expected, "roundtrip failed for {}", expected);
        }
    }

    #[test]
    fn distinct_paths_yield_distinct_triples() {
        let a = encode_path("/home/user");
        let b = encode_path("/home/user2");
        assert_ne!(a, b);

        let c = encode_path("/home/user/docs");
        assert_ne!(a, c);

        // 相同组件数组应产生相同三元组
        let d = encode_path("/home/user");
        let e = encode_to_three(&["home", "user"]);
        assert_eq!(d, e, "相同组件数组应产生相同三元组");
    }
}
