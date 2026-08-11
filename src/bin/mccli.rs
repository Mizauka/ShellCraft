//! mccli — Minecraft 风格终端命令工具
//!
//! 将 Minecraft 命令语法映射到文件系统操作，
//! 内部通过 `shell::CommandRunner` 适配 PowerShell / bash / cmd。
//!
//! 命令: /tp /setblock /fill /clone /kill /locate /testforblock /tellraw /op /gamemode /give /help

use num_bigint::BigInt;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::exit;
use string_to_digit::path::{components_to_linux, split_path};
use string_to_digit::shell::CommandRunner;
use string_to_digit::{decode_from_three, encode_to_three};

// =============================================================================
// ANSI 颜色
// =============================================================================
const RESET: &str = "\x1b[0m";
const GOLD: &str = "\x1b[38;5;220m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const GRAY: &str = "\x1b[90m";
const CYAN: &str = "\x1b[36m";
const YELLOW: &str = "\x1b[33m";

// =============================================================================
// 工具函数
// =============================================================================

fn chat(msg: &str) {
    println!("{GRAY}[CHAT]{RESET} {msg}");
}

fn success(msg: &str) {
    println!("{GREEN}[OK]{RESET} {msg}");
}

// =============================================================================
// Minecraft 风格报错/死亡提示
// =============================================================================

/// Minecraft 风格警告：黄色斜体，带“警告”语气
fn mc_chat(msg: &str) {
    println!("{YELLOW}[!] {msg}{RESET}");
}

/// Minecraft 风格致命错误（红字死亡提示）
fn mc_death(msg: &str) {
    println!("{RED}💀 {msg}{RESET}");
}

/// Minecraft 风格命令失败：红色"不能这样做"提示
fn mc_fail(msg: &str) {
    println!("{RED}[!] 不能这样做：{msg}{RESET}");
}

/// 生成一个随机的 Minecraft 式死亡信息
fn death_reason(cause: &str) -> String {
    let reasons = [
        format!("{cause} 掉进了虚空"),
        format!("{cause} 被炸死了"),
        format!("{cause} 在 y 轴坐标 {{{{RANDOM}}}} 处被击落"),
        format!("{cause} 试图在方块边界外放置自己"),
        format!("{cause} 被 {{{{ENTITY}}}} 杀死了"),
        format!("{cause} 尝试站在浮空方块上然后坠落"),
        format!("{cause} 打开了一个致命的箱子"),
        format!("{cause} 因坐标解析错误而迷失在维度中"),
    ];
    // 用时间做简易伪随机
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0) as usize;
    reasons[seed % reasons.len()].clone()
}

/// 将坐标文本解析为 (x, y, z)，支持任意大整数
fn parse_coords(args: &[String], start: usize) -> Result<(BigInt, BigInt, BigInt), String> {
    if args.len() < start + 3 {
        return Err("需要 3 个坐标参数 (X Y Z)".into());
    }
    let parse_one = |s: &str| -> Result<BigInt, String> {
        // 先用 i64 尝试，失败则用 BigInt 解析
        if let Ok(v) = s.parse::<i64>() {
            Ok(BigInt::from(v))
        } else {
            // 移除可能的前导正号
            let s = s.trim_start_matches('+');
            BigInt::parse_bytes(s.as_bytes(), 10)
                .ok_or_else(|| format!("无效坐标: {}", s))
        }
    };
    let x = parse_one(&args[start])?;
    let y = parse_one(&args[start + 1])?;
    let z = parse_one(&args[start + 2])?;
    Ok((x, y, z))
}

/// 坐标 → 路径字符串（Linux 风格展示）
fn coords_to_path(x: &BigInt, y: &BigInt, z: &BigInt) -> String {
    let comps = decode_from_three(x, y, z);
    components_to_linux(&comps)
}

/// 坐标 → 当前 OS 可实际 cd 的路径（Windows 盘符形式；无盘符则 None）
fn coords_to_os_path(x: &BigInt, y: &BigInt, z: &BigInt) -> Option<String> {
    let comps = decode_from_three(x, y, z);
    if cfg!(target_os = "windows") {
        // 首组件若是单字母盘符 → 渲染为 D:\... 并可实际 cd
        if let Some(first) = comps.first() {
            if first.len() == 1 && first.as_bytes()[0].is_ascii_alphabetic() {
                let rendered = string_to_digit::path::components_to_windows(&comps);
                return Some(rendered);
            }
        }
        None
    } else {
        Some(components_to_linux(&comps))
    }
}

/// 输出机器可读的 cd 标记，供 shell 集成捕获并真正切换目录
fn emit_cd_marker(path: &str) {
    // 该行不会被普通用户看到（shell 集成消费它）
    println!("__MCCLI_CD__ {}", path);
}

/// 确认提示
fn confirm(msg: &str) -> bool {
    print!("{YELLOW}[?] {msg} (y/N): {RESET}");
    io::stdout().flush().ok();
    let mut line = String::new();
    io::stdin().read_line(&mut line).ok();
    matches!(line.trim().to_lowercase().as_str(), "y" | "yes")
}

// =============================================================================
// 全局 CommandRunner
// =============================================================================

lazy_static::lazy_static! {
    static ref RUNNER: CommandRunner = CommandRunner::detect();
}

// =============================================================================
// 命令实现
// =============================================================================

fn cmd_tp(args: &[String]) {
    // 模式判断：
    //   /tp <x y z>                    → 坐标传送到路径 (cd)
    //   /tp <路径>                     → cd 到指定路径
    //   /tp <文件> <x y z>             → 移动文件到坐标路径 (mv)
    //   /tp <文件> <路径>              → 移动文件到指定路径 (mv)

    // 单参数：可能是 1 个坐标（无效）或路径
    if args.len() == 1 {
        let target = &args[0];
        // 单个数字无意义，当作路径
        let path = Path::new(target);
        if path.exists() {
            chat(&format!("传送到路径: {GOLD}{}{RESET}", target));
            println!("  → cd {}", target);
            // 输出机器可读 cd 标记，让 shell 集成真正切换目录
            if let Ok(canon) = path.canonicalize() {
                let canon_str = canon.to_string_lossy().to_string();
                // Windows canonicalize 返回 \\?\C:\... 形式，清理前缀便于 Set-Location
                let clean = canon_str.trim_start_matches(r"\\?\").to_string();
                emit_cd_marker(&clean);
                let comps = split_path(&clean);
                if !comps.is_empty() {
                    let (a, b, c) = encode_to_three(&comps);
                    println!("  坐标 (X Y Z): {CYAN}{} {} {}{RESET}", a, b, c);
                }
            } else {
                emit_cd_marker(target);
            }
        } else {
            mc_fail(&format!("路径不存在: {}", target));
        }
        return;
    }

    // 恰好 3 个参数且是数字 → 坐标传送
    if args.len() == 3 && is_numeric_coords(args) {
        let (x, y, z) = parse_coords(args, 0).unwrap();
        let path = coords_to_path(&x, &y, &z);
        chat(&format!("传送到: {GOLD}{}{RESET}", path));
        println!("  → cd {}", path);
        // 尝试用当前 OS 渲染真实可 cd 的路径
        if let Some(os_path) = coords_to_os_path(&x, &y, &z) {
            emit_cd_marker(&os_path);
        }
        return;
    }

    // 2 个以上参数：/tp <文件> <目标>
    if args.len() >= 2 {
        let src = &args[0];
        let rest = &args[1..];
        // 若剩余参数恰为 3 个数字 → 目标 = 坐标路径
        let dst = if rest.len() == 3 && is_numeric_coords(rest) {
            let (x, y, z) = parse_coords(rest, 0).unwrap();
            coords_to_path(&x, &y, &z)
        } else {
            // 否则后一个参数即目标路径（支持带空格）
            rest.join(" ")
        };
        match RUNNER.move_path(Path::new(src), Path::new(&dst)) {
            Ok(_) => success(&format!("{} → {}", src, dst)),
            Err(e) => mc_death(&format!("移动失败：{} 没能抵达目的地：{}", src, e)),
        }
        return;
    }

    mc_fail("用法:\n  /tp <x y z>  (cd)\n  /tp <路径>   (cd)\n  /tp <文件> <x y z>  (mv)\n  /tp <文件> <路径>   (mv)");
}

/// 严格解析 3 个坐标（全部必须是数字）
fn parse_coords_strict(args: &[String]) -> Result<(BigInt, BigInt, BigInt), String> {
    if args.len() != 3 {
        return Err("需要 3 个坐标参数".into());
    }
    let is_num = |s: &str| {
        let s = s.trim_start_matches('+');
        s.chars().all(|c| c.is_ascii_digit())
            || (s.starts_with('-') && s[1..].chars().all(|c| c.is_ascii_digit()))
    };
    if !args.iter().all(|s| is_num(s)) {
        return Err("不是数字坐标".into());
    }
    parse_coords(args, 0)
}

/// 判断参数是否为数字坐标
fn is_numeric_coords(args: &[String]) -> bool {
    parse_coords_strict(args).is_ok()
}

fn cmd_setblock(args: &[String]) {
    if args.len() < 4 {
        mc_fail("用法: /setblock <x y z> <内容>");
        return;
    }
    let (x, y, z) = match parse_coords(args, 0) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let content = args[3..].join(" ");
    let path_str = coords_to_path(&x, &y, &z);
    let path = Path::new(&path_str);

    if path.is_dir() {
        chat(&format!("目标 {} 是目录，将替换为文件", path_str));
        if confirm("删除此目录并创建文件?") {
            RUNNER.delete_path(path).ok();
        } else {
            chat("已取消");
            return;
        }
    }

    match RUNNER.write_file(path, &content) {
        Ok(_) => success(&format!("方块已放置: {} ← {}", path_str, &content[..content.len().min(40)])),
        Err(e) => mc_death(&format!("方块无法放置：{}", e)),
    }
}

fn cmd_fill(args: &[String]) {
    if args.len() < 7 {
        mc_fail("用法: /fill <x1 y1 z1> <x2 y2 z2> <内容>  (air = 删除)");
        return;
    }
    let (x1, y1, z1) = match parse_coords(args, 0) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let (x2, y2, z2) = match parse_coords(args, 3) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let content = args[6..].join(" ");

    let p1 = coords_to_path(&x1, &y1, &z1);
    let p2 = coords_to_path(&x2, &y2, &z2);
    let _ = (&x2, &y2, &z2);

    if content.eq_ignore_ascii_case("air") {
        chat(&format!("填充 air (删除): {} ~ {}", p1, p2));
        if confirm("确认删除范围内的所有文件和目录?") {
            fill_range(&x1, &y1, &z1, &x2, &y2, &z2, true, "");
        }
    } else {
        chat(&format!("填充: {} ~ {} ← {}", p1, p2, &content[..content.len().min(20)]));
        fill_range(&x1, &y1, &z1, &x2, &y2, &z2, false, &content);
    }
}

fn fill_range(x1: &BigInt, y1: &BigInt, z1: &BigInt,
              x2: &BigInt, y2: &BigInt, z2: &BigInt,
              is_air: bool, content: &str) {
    let one = BigInt::from(1);
    let max_steps = 100i64;

    let mut count = 0i64;
    let mut x = x1.clone();
    while &x <= x2 && count < max_steps {
        let mut y = y1.clone();
        while &y <= y2 && count < max_steps {
            let mut z = z1.clone();
            while &z <= z2 && count < max_steps {
                let p = coords_to_path(&x, &y, &z);
                let path = Path::new(&p);
                if is_air {
                    RUNNER.delete_path(path).ok();
                } else {
                    RUNNER.write_file(path, content).ok();
                }
                count += 1;
                z += &one;
            }
            y += &one;
        }
        x += &one;
    }
    if count >= max_steps {
        chat(&format!("已达到安全上限 {} 个方块", max_steps));
    }
    success(&format!("共处理 {} 个方块", count));
}

fn cmd_clone(args: &[String]) {
    if args.len() < 9 {
        mc_fail("用法: /clone <x1 y1 z1> <x2 y2 z2> <x y z>");
        return;
    }
    let (x1, y1, z1) = match parse_coords(args, 0) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let (x2, y2, z2) = match parse_coords(args, 3) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let _ = (&x2, &y2, &z2); // 框选终点，当前简化为单点 clone
    let (tx, ty, tz) = match parse_coords(args, 6) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };

    let src = coords_to_path(&x1, &y1, &z1);
    let dst = coords_to_path(&tx, &ty, &tz);
    chat(&format!("克隆: {} → {}", src, dst));

    match RUNNER.copy_path(Path::new(&src), Path::new(&dst)) {
        Ok(()) => success("克隆完成"),
        Err(e) => mc_death(&format!("克隆失败：{}", e)),
    }
}

fn cmd_kill(args: &[String]) {
    match args.first().map(|s| s.as_str()) {
        None => {
            mc_death("你死了... 玩家已从世界中移除，退出 mccli");
            exit(0);
        }
        Some("@e") => {
            if confirm("确定要杀死当前用户的所有进程?") {
                match RUNNER.kill_all_user_processes() {
                    Ok(()) => chat("所有实体已清除"),
                    Err(e) => mc_fail(&format!("实体清除失败：{}", e)),
                }
            }
        }
        Some(target) => {
            let path = Path::new(target);
            if path.exists() {
                match RUNNER.delete_path(path) {
                    Ok(()) => success(&format!("已删除 {}", target)),
                    Err(e) => mc_death(&format!("{} 没能被删除：{}", target, e)),
                }
            } else {
                chat(&format!("尝试杀死进程: {}", target));
                match RUNNER.kill_process(target) {
                    Ok(()) => success(&format!("已杀死进程 {}", target)),
                    Err(e) => mc_fail(&format!("无法杀死 {}：{}", target, e)),
                }
            }
        }
    }
}

fn cmd_locate(args: &[String]) {
    let Some(first_arg) = args.first() else {
        // /locate → 显示当前位置坐标
        match std::env::current_dir() {
            Ok(cwd) => {
                let cwd_str = cwd.to_string_lossy().to_string();
                chat(&format!("当前位置: {GOLD}{}{RESET}", cwd_str));
                let comps = split_path(&cwd_str);
                if !comps.is_empty() {
                    let (a, b, c) = encode_to_three(&comps);
                    println!("  坐标 (X Y Z): {CYAN}{} {} {}{RESET}", a, b, c);
                } else {
                    println!("  坐标: {CYAN}(根目录, Z=2){RESET}");
                }
            }
            Err(e) => mc_fail(&format!("无法获取当前位置：{}", e)),
        }
        return;
    };

    let arg = first_arg.as_str();

    // 路径模式判定：只有含目录分隔符、以 . 开头、或形如 "X:" 盘符的才视为路径。
    // 裸名（如 WeGameApps）一律进入搜索模式，避免把当前目录下恰好存在的
    // 同名目录误判为绝对路径。
    let is_path = arg.contains('/') || arg.contains('\\')
        || arg.starts_with('.')
        || (arg.len() == 2 && arg.as_bytes()[1] == b':' && arg.as_bytes()[0].is_ascii_alphabetic());

    // /locate <路径> → 输出路径的 xyz
    if is_path {
        let normalized = arg.replace('\\', "/");
        let comps = split_path(&normalized);
        chat(&format!("路径: {GOLD}{}{RESET}", arg));
        if comps.is_empty() {
            println!("  坐标 (X Y Z): {CYAN}(根目录, Z=2){RESET}");
        } else {
            let (a, b, c) = encode_to_three(&comps);
            println!("  组件: {:?}", comps);
            println!("  坐标 (X Y Z): {CYAN}{} {} {}{RESET}", a, b, c);
        }
        return;
    }

    // 否则：搜索模式（find / whereis），支持可选半径
    // /locate <名称> [半径]
    let radius = if args.len() >= 2 {
        args[1].parse::<usize>().unwrap_or(6)
    } else {
        6
    };
    locate_search(arg, radius);
}

/// 搜索结果项：路径 + 是否为文件 + 距当前目录的层数
struct LocateHit {
    path: String,
    is_command: bool,
    distance: usize, // 距当前目录的半径（层数），越近越像 MC 的最近结构
}

/// 全局搜索预算：最多访问的目录数，防止在盘符根等巨型目录树下卡死
const MAX_VISITS: usize = 2000;

/// 搜索模式：像 MC 按半径搜索——从当前坐标出发，向上/向下搜索，
/// 同时覆盖 PATH 可执行命令与常用目录（主目录、盘符根）。
/// 用目录访问预算限制总量，避免在 C:\ G:\ 等巨型树下卡死。
/// 结果按距离排序（最近的优先），报告路径 + 坐标 + 距离。
fn locate_search(query: &str, radius: usize) {
    // 半径上限保护：防止用户输入超大半径导致卡死
    let radius = radius.min(8);
    chat(&format!("搜索: {GOLD}{query}{RESET}  半径: {radius}"));
    let cwd = std::env::current_dir().unwrap_or_else(|_| ".".into());
    let mut results: Vec<LocateHit> = Vec::new();
    let mut budget = MAX_VISITS;
    let q = query.to_lowercase();

    // 1. PATH 可执行命令（whereis 语义）
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            if budget == 0 {
                break;
            }
            if dir.as_os_str().is_empty() {
                continue;
            }
            for ext in ["", ".exe", ".bat", ".cmd", ".ps1"] {
                let candidate = dir.join(format!("{}{}", query, ext));
                if candidate.exists() {
                    results.push(LocateHit {
                        path: candidate.to_string_lossy().to_string(),
                        is_command: true,
                        distance: radius + 1,
                    });
                }
            }
        }
    }

    // 2. 向上搜索：从当前目录向父目录走 radius 层，每层检查直接子项
    {
        let mut current = cwd.clone();
        for up in 0..=radius {
            if budget == 0 {
                break;
            }
            if let Ok(entries) = std::fs::read_dir(&current) {
                budget = budget.saturating_sub(1);
                for entry in entries.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.to_lowercase() == q {
                        results.push(LocateHit {
                            path: path.to_string_lossy().to_string(),
                            is_command: false,
                            distance: up,
                        });
                    }
                }
            }
            // 到达根目录后停止向上
            if !current.pop() {
                break;
            }
        }
    }

    // 3. 向下搜索：从当前目录递归，深度 ≤ radius
    {
        let mut stack: Vec<(PathBuf, usize)> = vec![(cwd.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            if budget == 0 || depth >= radius {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&dir) {
                budget = budget.saturating_sub(1);
                for entry in entries.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.to_lowercase() == q {
                        results.push(LocateHit {
                            path: path.to_string_lossy().to_string(),
                            is_command: false,
                            distance: depth + 1,
                        });
                    }
                    if path.is_dir() {
                        stack.push((path, depth + 1));
                    }
                }
            }
        }
    }

    // 4. 常用目录（主目录、各盘符根）：浅搜，深度 ≤ 2，受预算保护
    {
        let mut common_dirs: Vec<PathBuf> = Vec::new();
        if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
            common_dirs.push(PathBuf::from(home));
        }
        if cfg!(target_os = "windows") {
            // 枚举存在的盘符根（浅搜 2 层，避免 C:\ G:\ 卡死）
            for letter in b'A'..=b'Z' {
                let root = format!("{}:\\", letter as char);
                let p = PathBuf::from(&root);
                if p.exists() {
                    common_dirs.push(p);
                }
            }
        } else {
            common_dirs.push(PathBuf::from("/home"));
            common_dirs.push(PathBuf::from("/usr/local/bin"));
            common_dirs.push(PathBuf::from("/opt"));
        }

        for base in common_dirs {
            if base == cwd {
                continue; // 已在步骤 2/3 覆盖
            }
            let mut stack: Vec<(PathBuf, usize)> = vec![(base, 0)];
            while let Some((dir, depth)) = stack.pop() {
                if budget == 0 || depth >= 2 {
                    continue;
                }
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    budget = budget.saturating_sub(1);
                    for entry in entries.flatten() {
                        let path = entry.path();
                        let name = entry.file_name().to_string_lossy().to_string();
                        if name.to_lowercase() == q {
                            results.push(LocateHit {
                                path: path.to_string_lossy().to_string(),
                                is_command: false,
                                distance: radius,
                            });
                        }
                        if path.is_dir() {
                            stack.push((path, depth + 1));
                        }
                    }
                }
            }
        }
    }

    // 去重 + 按距离排序（最近的优先，像 MC 的最近结构）
    let mut seen = std::collections::HashSet::new();
    results.retain(|r| seen.insert(r.path.clone()));
    results.sort_by_key(|r| r.distance);

    if results.is_empty() {
        mc_chat(&format!("未找到与 '{query}' 匹配的实体"));
        return;
    }

    // 限制显示数量
    let limit = 10;
    let shown = results.len().min(limit);
    println!("{}找到 {} 个匹配项（显示前 {} 个，按距离排序）{}", GRAY, results.len(), shown, RESET);
    for hit in results.iter().take(shown) {
        let kind = if hit.is_command { "命令" } else { "文件" };
        let comps = split_path(&hit.path);
        let coord_display = if comps.is_empty() {
            "(根,Z=2)".to_string()
        } else {
            let (a, b, c) = encode_to_three(&comps);
            format!("{} {} {}", a, b, c)
        };
        println!("  [{}] 距离{}  {}:{} {}{}", kind, hit.distance, GRAY, RESET, hit.path, RESET);
        println!("  {}   ⤷ 坐标: {}{}{}", GRAY, CYAN, coord_display, RESET);
    }
}

fn cmd_testforblock(args: &[String]) {
    if args.len() < 3 {
        mc_fail("用法: /testforblock <x y z>");
        return;
    }
    let (x, y, z) = match parse_coords(args, 0) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let path_str = coords_to_path(&x, &y, &z);
    let path = Path::new(&path_str);

    match RUNNER.stat_path(path) {
        Ok(info) => {
            if !info.exists {
                chat(&format!("{} → {RED}{}{RESET}（不存在）", path_str, info.kind_str()));
            } else {
                let kind = if info.is_dir { "目录 (Tree)" } else { "文件 (Blob)" };
                let perms = if info.readonly { "r--" } else { "rw-" };
                chat(&format!("{} → {GREEN}{}{RESET} | 大小: {} | 权限: {}",
                              path_str, kind, info.size, perms));
            }
        }
        Err(e) => mc_fail(&format!("无法检测方块：{}", e)),
    }
}

fn cmd_tellraw(args: &[String]) {
    if args.len() < 3 {
        mc_fail("用法: /tellraw <x y z>");
        return;
    }
    let (x, y, z) = match parse_coords(args, 0) {
        Ok(c) => c,
        Err(e) => { mc_fail(&e); return; }
    };
    let path_str = coords_to_path(&x, &y, &z);
    let path = Path::new(&path_str);

    if path.is_dir() {
        println!("{GOLD}═══ {} 内容 ═══{RESET}", path_str);
        match RUNNER.list_dir(path) {
            Ok(entries) => {
                for e in entries {
                    let kind = if e.is_dir { "[DIR]" } else { "[FILE]" };
                    println!("  {kind} {}  ({} B)", e.name, e.size);
                }
            }
            Err(e) => mc_fail(&format!("无法进入目录：{}", e)),
        }
    } else {
        match RUNNER.read_file(path) {
            Ok(content) => {
                println!("{GOLD}═══ {} {RESET}", path_str);
                println!("{}", content);
            }
            Err(e) => mc_death(&format!("书架是空的：{}", e)),
        }
    }
}

fn cmd_op(_args: &[String]) {
    chat("操作员模式: 需要管理员权限才能执行特权命令");
    if cfg!(target_os = "windows") {
        chat("提示: 以管理员身份运行终端可获得等效于 /op 的权限");
    } else {
        chat("提示: 使用 sudo 前缀可获得等效于 /op 的权限");
        println!("  → sudo -i  或  su -");
    }
}

fn cmd_gamemode(args: &[String]) {
    if args.is_empty() {
        mc_fail("用法: /gamemode <mode> [文件]  (mode: 777, 644, 755 等)");
        return;
    }
    let mode = &args[0];

    if args.len() == 1 {
        chat(&format!("设置默认文件权限为: {GOLD}{mode}{RESET}"));
        let umask = match mode.as_str() {
            "777" => "000",
            "755" => "022",
            "644" => "133",
            "700" => "077",
            _ => { mc_fail("未知权限模式，支持: 777 755 644 700"); return; }
        };
        println!("  → umask {}", umask);
    } else {
        let file = &args[1];
        chat(&format!("设置 {} 权限为 {}", file, mode));
        match RUNNER.chmod(Path::new(file), mode) {
            Ok(()) => success("权限已更新"),
            Err(e) => mc_fail(&format!("权限修改失败：{}", e)),
        }
    }
}  // cmd_gamemode

fn cmd_give(args: &[String]) {
    if args.len() < 2 {
        mc_fail("用法: /give <@s|玩家> <路径>");
        return;
    }
    let target = &args[0];
    let file = &args[1];

    if target == "@s" || target == "@p" {
        chat(&format!("将 {} 所有权赋予当前用户", file));
        let user = RUNNER.get_username();
        match RUNNER.chown(Path::new(file), &user) {
            Ok(()) => success(&format!("{} 现在属于你了!", file)),
            Err(e) => mc_fail(&format!("所有权转移失败：{}", e)),
        }
    } else {
        mc_fail("目前仅支持 @s (self) 目标选择器");
    }
}

fn cmd_help(_args: &[String]) {
    println!("{GOLD}╔══════════════════════════════════════════════════╗{RESET}");
    println!("{GOLD}║         mccli — Minecraft 终端命令工具           ║{RESET}");
    println!("{GOLD}╚══════════════════════════════════════════════════╝{RESET}");
    println!("
{GOLD}传送与导航{RESET}
  {CYAN}/tp <x y z>{RESET}                传送到坐标路径（cd）
  {CYAN}/tp <路径>{RESET}                 传送到指定路径（cd）
  {CYAN}/tp <文件> <x y z>{RESET}         移动文件到坐标路径
  {CYAN}/tp <文件> <路径>{RESET}          移动文件到指定路径
  {CYAN}/locate [路径|名称] [半径]{RESET}  无参=当前坐标；路径=xyz；名称=按半径搜索

{GOLD}方块操作{RESET}
  {CYAN}/setblock <x y z> <内容>{RESET}   在坐标处放置方块（写文件）
  {CYAN}/fill <x1 y1 z1> <x2 y2 z2> <内容>{RESET}  批量填充
  {CYAN}/clone <x1..> <x2..> <x y z>{RESET}  复制区域到目标

{GOLD}实体管理{RESET}
  {CYAN}/list{RESET}                      列出当前目录（ls/dir）
  {CYAN}/list <x y z>{RESET}              列出坐标对应路径
  {CYAN}/list <路径>{RESET}               列出指定路径
  {CYAN}/list <用户>{RESET}               列出用户的进程/主目录

{GOLD}查询{RESET}
  {CYAN}/testforblock <x y z>{RESET}      检测方块（stat 文件）
  {CYAN}/tellraw <x y z>{RESET}           读取方块内容（cat 文件 / ls 目录）

{GOLD}权限与物品{RESET}
  {CYAN}/op{RESET}                        查看管理员权限提示
  {CYAN}/gamemode <权限>{RESET}           设置默认文件权限
  {CYAN}/give @s <文件>{RESET}            获取文件所有权

{GOLD}系统{RESET}
  {CYAN}/run <命令>...{RESET}             直接执行系统命令并返回输出

{GOLD}提示{RESET}
  使用 {CYAN}/help{RESET} 查看此帮助
  坐标 (X Y Z) 是三个整数，映射到文件系统路径
");
}

// =============================================================================
// /list — 列出内容（mc 的 list 在线的玩家 → 这里映射为 ls/dir）
// =============================================================================

fn cmd_list(args: &[String]) {
    // /list <x y z> — 列出坐标对应路径
    if args.len() == 3 && is_numeric_coords(args) {
        let (x, y, z) = parse_coords(args, 0).unwrap();
        let path = coords_to_path(&x, &y, &z);
        // 优先用当前 OS 的真实路径（Windows 盘符形式）
        let os_path = coords_to_os_path(&x, &y, &z);
        let p = os_path.map(PathBuf::from).unwrap_or_else(|| Path::new(&path).to_path_buf());
        if p.exists() {
            list_path(&p);
        } else {
            mc_fail(&format!("坐标对应路径不存在: {}", path));
        }
        return;
    }

    match args.first() {
        None => {
            // /list — 列出当前目录（等价 ls / dir）
            list_path(&std::env::current_dir().unwrap_or_else(|_| ".".into()));
        }
        Some(arg) => {
            let arg_str = arg.as_str();
            // 判断是路径还是用户：路径包含分隔符 / 或 \，或已存在于文件系统
            let looks_like_path = arg_str.contains('/') || arg_str.contains('\\')
                || arg_str.starts_with('.')
                || Path::new(arg_str).exists();

            if looks_like_path {
                list_path(Path::new(arg_str));
            } else {
                // 用户模式：列出该用户主目录或进程
                list_user(arg_str);
            }
        }
    }
}

/// 列出路径内容（目录 → 列表；文件 → 直接显示）
fn list_path(path: &Path) {
    if path.is_file() {
        match RUNNER.read_file(path) {
            Ok(content) => {
                println!("{GOLD}═══ {} {RESET}", path.display());
                println!("{}", content);
            }
            Err(e) => mc_death(&format!("无法打开卷轴：{}", e)),
        }
        return;
    }

    let display = if path.as_os_str().is_empty() { "/".to_string() } else { path.display().to_string() };
    println!("{GOLD}═══ {} 内容 ═══{RESET}", display);

    match RUNNER.list_dir(path) {
        Ok(entries) => {
            if entries.is_empty() {
                println!("  {GRAY}(空目录){RESET}");
            }
            for e in &entries {
                let kind = if e.is_dir { "[DIR] " } else { "[FILE]" };
                let coords = path_to_coords_str(path, &e.name);
                println!("  {kind}  {:<24}  {:>10} B  {GRAY}@({}){RESET}",
                         e.name, e.size, coords);
            }
        }
        Err(e) => mc_fail(&format!("无法读取世界：{}", e)),
    }
}

/// 用户模式：列出该用户的进程和主目录
fn list_user(user: &str) {
    let home = if cfg!(target_os = "windows") {
        std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())
    } else {
        format!("/home/{}", user)
    };
    println!("{GOLD}═══ 玩家 {user} ═══{RESET}");

    // 主目录
    let home_path = Path::new(&home);
    if home_path.exists() {
        println!("{GRAY}主目录: {}{RESET}", home);
        if RUNNER.list_dir(home_path).is_ok() {
            list_path(home_path);
        }
    } else {
        println!("{GRAY}主目录不存在: {}{RESET}", home);
    }

    // 进程列表（用 tasklist / ps，避免 powershell Get-Process 子进程卡死）
    println!("{GRAY}运行中进程:{RESET}");
    let result = if cfg!(target_os = "windows") {
        // tasklist 快且稳定，不会像 Get-Process 枚举 UserName 那样卡住
        std::process::Command::new("tasklist")
            .args(["/FO", "TABLE", "/NH"])
            .output()
    } else {
        std::process::Command::new("sh")
            .args(["-c", &format!("ps -u {}", user)])
            .output()
    };
    match result {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.trim().is_empty() {
                println!("  {GRAY}(无进程){RESET}");
            } else {
                // 截断显示，避免超长
                let lines: Vec<&str> = text.lines().collect();
                if lines.len() > 30 {
                    for l in lines.iter().take(30) {
                        println!("  {}", l);
                    }
                    println!("  {GRAY}... 共 {} 行{RESET}", lines.len());
                } else {
                    println!("{}", text);
                }
            }
        }
        Err(e) => mc_fail(&format!("无法侦察玩家进程：{}", e)),
    }
}

/// 将子路径编码为坐标字符串（供显示）
fn path_to_coords_str(parent: &Path, child: &str) -> String {
    let full = if parent.as_os_str().is_empty() {
        format!("/{}", child)
    } else {
        parent.join(child).to_string_lossy().to_string()
    };
    let comps = split_path(&full);
    if comps.is_empty() {
        return "(根,Z=2)".to_string();
    }
    let (a, b, c) = encode_to_three(&comps);
    format!("{} {} {}", a, b, c)
}

// =============================================================================
// /run — 直接执行系统命令
// =============================================================================

fn cmd_run(args: &[String]) {
    if args.is_empty() {
        mc_fail("/run 需要一个命令。用法: /run <命令>...");
        return;
    }
    let program = &args[0];
    let cmd_args = &args[1..];

    chat(&format!("执行: {GOLD}{}{RESET}", args.join(" ")));

    let result = if cmd_args.is_empty() {
        std::process::Command::new(program).output()
    } else {
        std::process::Command::new(program).args(cmd_args).output()
    };

    match result {
        Ok(output) => {
            // stdout
            if !output.stdout.is_empty() {
                print!("{}", String::from_utf8_lossy(&output.stdout));
            }
            // stderr
            if !output.stderr.is_empty() {
                eprint!("{}", String::from_utf8_lossy(&output.stderr));
            }
            if output.status.success() {
                success("命令执行完成");
            } else {
                let code = output.status.code().unwrap_or(1);
                mc_fail(&format!("命令退出码 {code} — {}", death_reason(&args.join(" "))));
            }
        }
        Err(e) => {
            mc_death(&format!("{} 发生了致命错误：{}", args.join(" "), e));
            mc_fail(&format!("无法执行 `{}`：{}", program, e));
        }
    }
}

// =============================================================================
// 命令路由
// =============================================================================

fn dispatch(cmd: &str, args: &[String]) {
    match cmd {
        "tp"          => cmd_tp(args),
        "setblock"    => cmd_setblock(args),
        "fill"        => cmd_fill(args),
        "clone"       => cmd_clone(args),
        "kill"        => cmd_kill(args),
        "list"        => cmd_list(args),
        "locate"      => cmd_locate(args),
        "testforblock"=> cmd_testforblock(args),
        "tellraw"     => cmd_tellraw(args),
        "op"          => cmd_op(args),
        "gamemode"    => cmd_gamemode(args),
        "give"        => cmd_give(args),
        "run"         => cmd_run(args),
        "help" | "?"  => cmd_help(args),
        "exit" | "quit" => {
            chat("退出 mccli");
            exit(0);
        }
        _ => {
            mc_fail(&format!("未知命令: /{}", cmd));
            mc_chat("输入 /help 查看可用命令");
        }
    }
}

/// 简单的 tokenizer：按空格拆分，支持引号
fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quote = false;
    let mut quote_char = '"';

    for ch in line.chars() {
        if in_quote {
            if ch == quote_char {
                in_quote = false;
                tokens.push(current.clone());
                current.clear();
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(current.clone());
                current.clear();
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

// =============================================================================
// 主入口
// =============================================================================
//
// 三种入口：
//   ①   mcli /give @p diamond      一次性命令（CLI transport）
//   ②   mcli                         进入交互式 MC 虚拟终端（REPL）
//   ③   /give @p diamond            shell 集成后直接输入（隐式转成 mcli /give ...）
//
// 顶层子命令：
//   mcli install-shell              安装 shell 集成（/xxx 自动转交 mcli）
//   mcli uninstall-shell            卸载 shell 集成
//   mcli help                       显示帮助

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // 顶层模式：没有参数 → 进入 REPL
    if args.is_empty() {
        run_repl();
        return;
    }

    // 顶层子命令
    match args[0].as_str() {
        "install-shell" => {
            install_shell();
            return;
        }
        "uninstall-shell" => {
            uninstall_shell();
            return;
        }
        "help" | "--help" | "-h" => {
            print_launcher_help();
            return;
        }
        "version" | "--version" | "-v" => {
            println!("mccli {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }

    // ① 一次性命令：mcli /give @p diamond
    // 把参数合并为一行，交给命令处理器
    let line = args.join(" ");
    run_command_line(&line);
}

// =============================================================================
// 一次性命令执行
// =============================================================================

/// 执行单条命令（接受 "give @p diamond" 或 "/give @p diamond"）
fn run_command_line(line: &str) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let starts_with_slash = trimmed.starts_with('/');
    let content = if starts_with_slash { &trimmed[1..] } else { trimmed };

    // 支持 "mcli give @p diamond" 与 "mcli /give @p diamond" 两种形式
    let tokens = tokenize(content);
    if tokens.is_empty() {
        return;
    }
    let cmd = &tokens[0];
    let args = &tokens[1..];
    dispatch(cmd, args);
}

// =============================================================================
// 交互式 REPL
// =============================================================================

fn run_repl() {
    println!("{GOLD}╔══════════════════════════════════════════════════╗{RESET}");
    println!("{GOLD}║   mccli — Minecraft 命令风格终端工具  v{}         ║{RESET}", env!("CARGO_PKG_VERSION"));
    println!("{GOLD}║   输入 /help 查看命令列表 · /exit 退出            ║{RESET}");
    println!("{GOLD}╚══════════════════════════════════════════════════╝{RESET}");
    println!();
    println!("{GRAY}玩家 {} 已加入游戏{RESET}", RUNNER.get_username());
    println!("{GRAY}终端: {} {RESET}", RUNNER.shell_name());
    println!("{GRAY}直接输入 /xxx，或一次性执行: mcli /xxx{RESET}\n");

    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut line = String::new();

    loop {
        print!("{GOLD}mcli>{RESET} ");
        io::stdout().flush().ok();

        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => {
                println!();
                chat("连接已断开");
                break;
            }
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !trimmed.starts_with('/') {
                    // REPL 内也接受不带 / 的命令
                    run_command_line(trimmed);
                    continue;
                }
                run_command_line(trimmed);
            }
            Err(e) => {
                mc_death(&format!("输入流崩溃：{}", e));
                break;
            }
        }
    }
}

// =============================================================================
// shell 集成
// =============================================================================

/// 安装 shell 集成，使直接输入 `/xxx` 时自动转交 mcli
fn install_shell() {
    match RUNNER.shell() {
        string_to_digit::shell::Shell::Pwsh => {
            // 追加到 PowerShell profile
            match install_pwsh() {
                Ok(()) => {
                    success("PowerShell 集成已安装");
                    println!("  ✓ 现在直接输入 /give @p diamond 即可");
                    println!("  重启 PowerShell 生效");
                }
                Err(e) => mc_fail(&format!("安装失败：{}", e)),
            }
        }
        string_to_digit::shell::Shell::Bash => {
            match install_bash() {
                Ok(()) => {
                    success("bash 集成已安装");
                    println!("  ✓ 现在直接输入 /give @p diamond 即可");
                    println!("  执行 source ~/.bashrc 或重启生效");
                }
                Err(e) => mc_fail(&format!("安装失败：{}", e)),
            }
        }
        string_to_digit::shell::Shell::Cmd => {
            match install_cmd() {
                Ok(()) => {
                    success("CMD 集成已安装");
                    println!("  ✓ 现在直接输入 /give @p diamond 即可");
                    println!("  重启 cmd 生效");
                }
                Err(e) => mc_fail(&format!("安装失败：{}", e)),
            }
        }
    }
}

/// 卸载 shell 集成
fn uninstall_shell() {
    match RUNNER.shell() {
        string_to_digit::shell::Shell::Pwsh => {
            match uninstall_pwsh() {
                Ok(()) => success("PowerShell 集成已卸载"),
                Err(e) => mc_fail(&format!("卸载失败：{}", e)),
            }
        }
        string_to_digit::shell::Shell::Bash => {
            match uninstall_bash() {
                Ok(()) => success("bash 集成已卸载"),
                Err(e) => mc_fail(&format!("卸载失败：{}", e)),
            }
        }
        string_to_digit::shell::Shell::Cmd => {
            match uninstall_cmd() {
                Ok(()) => success("CMD 集成已卸载"),
                Err(e) => mc_fail(&format!("卸载失败：{}", e)),
            }
        }
    }
}

/// 通过 PowerShell 自身查询当前用户的 profile 路径（避免硬编码位置）
fn pwsh_profile_path() -> io::Result<PathBuf> {
    // 优先使用提升对话中的 pwsh；找不到则用 powershell
    let output = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NoLogo", "-Command", "$PROFILE.CurrentUserCurrentHost"])
        .output();
    let out = match output {
        Ok(o) if o.status.success() => o,
        _ => {
            // 回退到 system32 powershell
            let sysroot = std::env::var("SystemRoot")
                .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "无法定位 SystemRoot"))?;
            let fallback = std::process::Command::new(
                Path::new(&sysroot).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"),
            )
            .args(["-NoProfile", "-NoLogo", "-Command", "$PROFILE.CurrentUserCurrentHost"])
            .output();
            match fallback {
                Ok(o) if o.status.success() => o,
                _ => return Err(io::Error::new(io::ErrorKind::NotFound, "无法执行 PowerShell 查询 profile 路径")),
            }
        }
    };

    let path_str = String::from_utf8_lossy(&out.stdout)
        .trim()
        .trim_matches('\0')
        .to_string();
    if path_str.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "PowerShell 未返回 profile 路径"));
    }
    Ok(PathBuf::from(path_str.trim_end_matches('\r').trim()))
}

/// PowerShell: 在 profile 里注册 Enter 拦截，把以 / 开头的输入改写为调用 mccli 后正常执行
fn install_pwsh() -> io::Result<()> {
    let profile_path = pwsh_profile_path()?;
    if let Some(parent) = profile_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let exe = std::env::current_exe()?.display().to_string();
    // PowerShell 脚本里用单引号包裹可执行文件路径，处理含空格/中文路径
    let exe_escaped = exe.replace('\'', "''");
    // 关键设计：
    //  - 不在 PSReadLine 处理器内部运行 mccli（会导致终端错位）。
    //  - 处理器只把 /xxx 改写成 Invoke-McCli 'xxx' 并 AcceptLine，
    //    让 PowerShell 在命令层正常执行函数 → 输出正常、Set-Location 持久化。
    //  - Invoke-McCli 捕获 mccli 输出，消费 __MCCLI_CD__ 标记并真正 cd。
    let content = format!(
        "# ---- mccli shell integration (DO NOT EDIT BELOW) ----\n\
         # mccli: 在命令层执行 mccli 并消费 __MCCLI_CD__ 标记实现真正 cd\n\
         $global:mccli_exe = '{exe_escaped}'\n\
         function Invoke-McCli([string]$__mccli_line) {{\n\
             $__mccli_cd = $null\n\
             $__mccli_out = & $global:mccli_exe $__mccli_line 2>&1 | Out-String\n\
             foreach ($__l in ($__mccli_out -split \"`n\")) {{\n\
                 if ($__l -match '^__MCCLI_CD__\\s+(.+)$') {{ $__mccli_cd = $Matches[1].Trim() }}\n\
                 elseif ($__l -ne '') {{ Write-Host $__l }}\n\
             }}\n\
             if ($__mccli_cd) {{\n\
                 try {{ Set-Location -Path $__mccli_cd -ErrorAction Stop; Write-Host ('已传送到: ' + $__mccli_cd) }}\n\
                 catch {{ Write-Host ('无法切换目录: ' + $__mccli_cd) -ForegroundColor DarkYellow }}\n\
             }}\n\
         }}\n\
         # 处理器：仅改写 + AcceptLine，不在此处运行外部程序\n\
         Import-Module PSReadLine -ErrorAction SilentlyContinue\n\
         if (Get-Module -Name PSReadLine) {{\n\
             Set-PSReadLineKeyHandler -Key Enter -BriefDescription 'mccli' -ScriptBlock {{\n\
                 param($key, $arg)\n\
                 $line = $null\n\
                 $cursor = $null\n\
                 [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line, [ref]$cursor)\n\
                 if ($line -match '^\\s*/') {{\n\
                     $full = $line.TrimStart()\n\
                     $body = $full.Substring(1).Replace(\"'\", \"''\")\n\
                     [Microsoft.PowerShell.PSConsoleReadLine]::RevertLine()\n\
                     [Microsoft.PowerShell.PSConsoleReadLine]::Insert(\"Invoke-McCli '$body'\")\n\
                     [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()\n\
                 }} else {{\n\
                     [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()\n\
                 }}\n\
             }}\n\
         }}\n\
         # ---- end mccli shell integration ----\n"
    );

    // 保留已有内容，替换旧 mccli 块
    let mut existing = String::new();
    if profile_path.exists() {
        existing = std::fs::read_to_string(&profile_path)?;
    }
    let mut cleaned = String::new();
    let mut in_block = false;
    for line in existing.lines() {
        if line.contains("mccli shell integration (DO NOT EDIT BELOW)") {
            in_block = true;
        }
        if in_block && line.contains("end mccli shell integration") {
            in_block = false;
            continue;
        }
        if !in_block {
            cleaned.push_str(line);
            cleaned.push('\n');
        }
    }
    if !cleaned.trim().is_empty() && !cleaned.ends_with('\n') {
        cleaned.push('\n');
    }
    cleaned.push_str(&content);
    std::fs::write(&profile_path, cleaned)?;
    println!("  已写入: {}", profile_path.display());
    Ok(())
}

fn uninstall_pwsh() -> io::Result<()> {
    let profile_path = pwsh_profile_path()?;
    if !profile_path.exists() {
        return Ok(());
    }
    let existing = std::fs::read_to_string(&profile_path)?;
    let mut cleaned = String::new();
    let mut in_block = false;
    for line in existing.lines() {
        if line.contains("mccli shell integration (DO NOT EDIT BELOW)") {
            in_block = true;
        }
        if in_block && line.contains("end mccli shell integration") {
            in_block = false;
            continue;
        }
        if !in_block {
            cleaned.push_str(line);
            cleaned.push('\n');
        }
    }
    std::fs::write(&profile_path, cleaned)?;
    Ok(())
}

/// bash: 在 .bashrc 添加拦截函数
fn install_bash() -> io::Result<()> {
    let home = std::env::var("HOME")
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "无 HOME 环境变量"))?;
    let exe = std::env::current_exe()?.display().to_string();
    let bashrc = PathBuf::from(&home).join(".bashrc");

    let block = format!(
        "\n# ---- mccli shell integration (DO NOT EDIT BELOW) ----\n\
         command_not_found_handle() {{\n\
             local lead=\"$1\"\n\
             if [[ \"$lead\" == /* ]]; then\n\
                 '{exe}' \"$@\"\n\
                 return $?\n\
             fi\n\
             return 127\n\
         }}\n\
         # ---- end mccli shell integration ----\n"
    );

    let mut existing = String::new();
    if bashrc.exists() {
        existing = std::fs::read_to_string(&bashrc)?;
    }
    let mut cleaned = strip_mc_block(&existing);
    cleaned.push_str(&block);
    std::fs::write(&bashrc, cleaned)?;
    println!("  已写入: {}", bashrc.display());
    Ok(())
}

fn uninstall_bash() -> io::Result<()> {
    let home = std::env::var("HOME")
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "无 HOME 环境变量"))?;
    let bashrc = PathBuf::from(&home).join(".bashrc");
    if !bashrc.exists() {
        return Ok(());
    }
    let existing = std::fs::read_to_string(&bashrc)?;
    std::fs::write(&bashrc, strip_mc_block(&existing))?;
    Ok(())
}

/// cmd: 创建 doskey 宏或 autoexec
fn install_cmd() -> io::Result<()> {
    let exe = std::env::current_exe()?.display().to_string();
    let home = std::env::var("USERPROFILE").map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(PathBuf::from))
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "无法定位用户目录"))?;
    let reg_path = home.join("mccli_cmd_macros.cmd");

    let content = format!(
        "@echo off\r\nREM ---- mccli shell integration (DO NOT EDIT BELOW) ----\r\n\
         doskey / = \"{exe}\" $*\r\n\
         REM ---- end mccli shell integration ----\r\n"
    );
    std::fs::write(&reg_path, content)?;
    println!("  已写入: {}", reg_path.display());
    println!("  提示: 在 AutoRun 中添加 `doskey /macrofile={}`", reg_path.display());
    Ok(())
}

fn uninstall_cmd() -> io::Result<()> {
    let home = std::env::var("USERPROFILE").map(PathBuf::from)
        .or_else(|_| std::env::var("HOME").map(PathBuf::from))
        .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "无法定位用户目录"))?;
    let reg_path = home.join("mccli_cmd_macros.cmd");
    if reg_path.exists() {
        std::fs::remove_file(&reg_path)?;
    }
    Ok(())
}

/// 从文本中移除 mccli 集成块
fn strip_mc_block(text: &str) -> String {
    let mut cleaned = String::new();
    let mut in_block = false;
    for line in text.lines() {
        if line.contains("mccli shell integration (DO NOT EDIT BELOW)") {
            in_block = true;
        }
        if in_block && line.contains("end mccli shell integration") {
            in_block = false;
            continue;
        }
        if !in_block {
            cleaned.push_str(line);
            cleaned.push('\n');
        }
    }
    cleaned
}

/// 顶层帮助
fn print_launcher_help() {
    println!("{GOLD}mccli — Minecraft 命令风格终端工具 v{}{RESET}", env!("CARGO_PKG_VERSION"));
    println!("
用法:
  {CYAN}mcli{RESET}                   进入交互式 MC 虚拟终端 (REPL)
  {CYAN}mcli /give @p diamond{RESET}     一次性执行命令
  {CYAN}mcli give @p diamond{RESET}      一次性执行（不带 / 也可）
  {CYAN}mcli install-shell{RESET}        安装 shell 集成（直接输入 /xxx）
  {CYAN}mcli uninstall-shell{RESET}      卸载 shell 集成
  {CYAN}mcli help{RESET}                 显示本帮助

三种入口:
  ① mcli /give @p diamond    — 一次性命令
  ② mcli                     — 进入 mcli> REPL
  ③ /give @p diamond         — 安装 shell 集成后直接输入
");
}
