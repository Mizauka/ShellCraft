# minecraft commands on pwsh/bash/cmd

把文件系统变成我的世界喵！
把路径变成 mc 坐标，把终端变成 MC 命令台喵。

---

## 核心：路径 ↔ Z³ 坐标

实现了把路径变成 mc 坐标喵
就像：`（路径）→（字符列表）→（嵌套数组）→（数组）→（大数）→（坐标）`
并突破了 int64 甚至 longlong 喵（任意大整数都行喵）

一条完整的双向可逆管道喵：

```
String[]
   │  UTF-8 编码
   ▼
byte[]
   │  VarInt framing（长度前缀，无分隔符）
   ▼
BigUint N ∈ ℕ
   │  三路位交织 bit_split3
   ▼
(Na, Nb, Nc) ∈ ℕ³
   │  ZigZag 解码
   ▼
(A, B, C) ∈ ℤ³   ← 最终坐标
```

- **任意有限 String[]** ↔ **(X, Y, Z)** 双向唯一对应喵
- 无限 long long，用 `IntChunks { chunks, negative }` 切成 i64/u64 块存储
- 无分隔符、无转义、无哈希碰撞喵（不是查表映射，是可计算的双射编码）
- 中文/emoji 也完全支持（UTF-8 多字节）喵

### 校验过的边界 📐

```
[] vs [""] vs ["A"] vs ["A","A"]
["A",""] vs ["","A"]   ← 顺序保留
["AA"] vs ["A","A"]    ← 结构不坍缩
["\n"] ["A,B"] ["A\0B"] ["你😀好"]   ← 任何字符都行
```

全部双向还原、无碰撞喵 ✓

---

## 命令：把 MC 指令变成终端命令

实现了把一堆 mc 指令变成了终端命令喵，比如：

### 传送与导航 
| 命令 | 效果 |
|------|------|
| `/tp <x y z>` | 传送到坐标路径（cd） |
| `/tp <路径>` | 传送到指定路径（cd） |
| `/tp <文件> <x y z>` | 移动文件到坐标路径（mv） |
| `/tp <文件> <路径>` | 移动文件到指定路径（mv） |
| `/locate` | 当前位置坐标 |
| `/locate <路径>` | 该路径的坐标 |
| `/locate <名称> [半径]` | 像 MC 按半径搜索（最近优先） |

### 方块操作 
| 命令 | 效果 |
|------|------|
| `/setblock <x y z> <内容>` | 放方块 = 写文件 |
| `/fill <x1 y1 z1> <x2 y2 z2> <内容>` | 批量填充 |
| `/fill ... air` | 批量删除（清空气） |
| `/clone <x1..> <x2..> <x y z>` | 复制区域（cp -r） |

### 实体管理 
| 命令 | 效果 |
|------|------|
| `/list` | 列出当前目录（ls/dir） |
| `/list <x y z>` | 列出坐标路径 |
| `/list <路径>` | 列出指定路径 |
| `/list <用户>` | 列出用户主目录 + 进程 |
| `/kill` | 退出 mccli |
| `/kill <文件>` | 删除文件 |
| `/kill <进程>` | 杀进程 |
| `/kill @e` | 杀当前用户所有进程 |

### 查询 
| 命令 | 效果 |
|------|------|
| `/testforblock <x y z>` | 检测方块（stat 文件） |
| `/tellraw <x y z>` | 读取方块（cat 文件 / ls 目录） |

### 权限与物品 
| 命令 | 效果 |
|------|------|
| `/op` | 管理员权限提示 |
| `/gamemode <权限>` | 设置默认文件权限 |
| `/give @s <文件>` | 获取文件所有权（chown） |

### 系统 
| 命令 | 效果 |
|------|------|
| `/run <命令>...` | 直接执行系统命令 |

---

## 三种入口

```
$ mccli /give @p diamond        ① 一次性命令
$ mccli                         ② 进入 mcli> 交互终端（REPL）
$ /give @p diamond              ③ 直接输入（shell 集成后）
```

shell 集成：
```
$ mccli install-shell           安装
$ mccli uninstall-shell         卸载
```

还使用 Invoke 突破了 Windows 限制使 pwsh 里可以用 `/` 开头喵 
PowerShell/bash/cmd 都能用，终端命令统一抽象（`shell.rs`）喵

---

## 构建与运行

```bash
cargo build --release            # 编译
cargo run --bin mccli            # 进入交互终端
cargo test                       # 跑测试（全过喵）
```

## 项目结构

```
src/
├── lib.rs          核心编解码（String[] ↔ Z³）
├── path.rs         文件路径 ↔ 三整数坐标
├── shell.rs        终端命令抽象（pwsh/bash/cmd 统一接口）
├── main.rs         核心库入口演示
└── bin/
    └── mccli.rs    Minecraft CLI（三种入口）
```

## 技术亮点

- **无哈希**：String[] ↔ Z³ 是可计算双射，不依赖哈希函数喵
- **任意精度**：BigInteger + 多 chunk，突破 int64/longlong
- **无分隔符协议**：VarInt 长度前缀，不会与数据内容冲突
- **平台无关**：路径编码统一，渲染时区分 Windows/Linux 盘符与根

> 喵！这是一个玩具，但底层编码是一个真正严格可逆的 MC 序列化协议喵 