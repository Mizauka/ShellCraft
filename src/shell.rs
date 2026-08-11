//! 终端命令抽象层
//!
//! 将 PowerShell / bash / cmd 的等价命令统一为内部操作，
//! 根据当前运行环境自动选择对应的实现。
//!
//! 内部命令表：
//!
//! | 内部命令        | 功能                        | pwsh              | bash              | cmd            |
//! |----------------|-----------------------------|-------------------|-------------------|----------------|
//! | ReadFile        | 读取文件内容                 | Get-Content       | cat               | type           |
//! | WriteFile       | 写入文件（覆盖）             | Set-Content       | > (redirect)      | echo >         |
//! | DeletePath      | 删除文件或目录               | Remove-Item       | rm -rf            | del / rmdir    |
//! | CreateDir       | 递归创建目录                 | New-Item -Force   | mkdir -p          | mkdir (recursive)|
//! | CopyPath        | 递归复制                    | Copy-Item -Recurse| cp -r             | robocopy /E    |
//! | MovePath        | 移动/重命名                  | Move-Item         | mv                | move           |
//! | StatPath        | 文件/目录元数据              | Get-Item          | stat              | dir (parsed)   |
//! | ListDir         | 列出目录内容                 | Get-ChildItem     | ls -la            | dir            |
//! | KillProcess     | 杀死进程                    | Stop-Process      | kill / pkill      | taskkill       |
//! | GetOwner        | 获取当前用户                 | $env:USERNAME     | $USER             | %USERNAME%     |
//! | Chmod           | 修改权限                    | icacls            | chmod             | icacls         |
//! | Chown           | 修改所有者                   | icacls /setowner  | chown             | icacls /setowner|
//! | CurrentDir      | 获取当前目录                 | Get-Location      | pwd               | cd (无参数)    |
//! | SetDate         | 设置系统时间                 | Set-Date          | date -s           | date           |
//! | BackgroundProc  | 后台启动进程                 | Start-Process     | nohup ... &       | start /B       |

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

// =============================================================================
// 终端类型
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    /// PowerShell (Windows)
    Pwsh,
    /// Bash / zsh / sh (Linux / macOS / Git Bash / WSL)
    Bash,
    /// cmd.exe (Windows)
    Cmd,
}

impl Shell {
    /// 自动检测当前终端类型
    pub fn detect() -> Self {
        if cfg!(target_os = "windows") {
            // 检查是否在 PowerShell 中
            let is_pwsh = std::env::var("PSModulePath").is_ok()
                || std::env::var("POWERSHELL_VERSION").is_ok();
            if is_pwsh {
                return Shell::Pwsh;
            }
            // 检查是否在 Git Bash / MSYS2 / WSL 中
            if std::env::var("SHELL").is_ok() || std::env::var("MSYSTEM").is_ok() {
                return Shell::Bash;
            }
            // 默认为 cmd
            Shell::Cmd
        } else {
            Shell::Bash
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Shell::Pwsh => "PowerShell",
            Shell::Bash => "bash",
            Shell::Cmd => "cmd",
        }
    }
}

// =============================================================================
// 内部命令执行器
// =============================================================================

pub struct CommandRunner {
    shell: Shell,
}

impl CommandRunner {
    pub fn new(shell: Shell) -> Self {
        Self { shell }
    }

    pub fn detect() -> Self {
        Self::new(Shell::detect())
    }

    pub fn shell_name(&self) -> &str {
        self.shell.name()
    }

    /// 获取当前终端类型
    pub fn shell(&self) -> Shell {
        self.shell
    }

    /// 执行原生命令并返回输出
    fn run(&self, program: &str, args: &[&str]) -> io::Result<Output> {
        Command::new(program).args(args).output()
    }

    /// 执行命令，检查是否成功
    fn run_ok(&self, program: &str, args: &[&str]) -> io::Result<bool> {
        Ok(Command::new(program).args(args).status()?.success())
    }

    // ---- 文件读取 ----

    pub fn read_file(&self, path: &Path) -> io::Result<String> {
        match self.shell {
            Shell::Pwsh => {
                let out = self.run("powershell", &["-Command", &format!("Get-Content -Raw '{}'", path.display())])?;
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            }
            Shell::Bash => {
                std::fs::read_to_string(path)
            }
            Shell::Cmd => {
                let out = self.run("cmd", &["/C", "type", &path.to_string_lossy()])?;
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            }
        }
    }

    // ---- 文件写入 ----

    pub fn write_file(&self, path: &Path, content: &str) -> io::Result<()> {
        // 确保父目录存在
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(path, content)
    }

    // ---- 递归创建目录 ----

    pub fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    // ---- 删除（文件或目录） ----

    pub fn delete_path(&self, path: &Path) -> io::Result<()> {
        if !path.exists() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "路径不存在"));
        }
        if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        }
    }

    // ---- 递归复制 ----

    pub fn copy_path(&self, src: &Path, dst: &Path) -> io::Result<()> {
        match self.shell {
            Shell::Pwsh => {
                self.run_ok("powershell", &[
                    "-Command",
                    &format!("Copy-Item -Recurse -Force '{}' '{}'", src.display(), dst.display()),
                ])?;
                Ok(())
            }
            Shell::Bash => {
                self.run_ok("cp", &["-r", &src.to_string_lossy(), &dst.to_string_lossy()])?;
                Ok(())
            }
            Shell::Cmd => {
                self.run_ok("robocopy", &[
                    &src.to_string_lossy(),
                    &dst.to_string_lossy(),
                    "/E", "/NFL", "/NDL", "/NJH", "/NJS",
                ])?;
                Ok(())
            }
        }
    }

    // ---- 移动/重命名 ----

    pub fn move_path(&self, src: &Path, dst: &Path) -> io::Result<()> {
        std::fs::rename(src, dst)
    }

    // ---- 获取文件状态 ----

    pub fn stat_path(&self, path: &Path) -> io::Result<FileInfo> {
        let meta = path.symlink_metadata()?;
        Ok(FileInfo {
            exists: true,
            is_dir: meta.is_dir(),
            is_file: meta.is_file(),
            size: meta.len(),
            readonly: meta.permissions().readonly(),
        })
    }

    // ---- 列出目录 ----

    pub fn list_dir(&self, path: &Path) -> io::Result<Vec<DirEntryInfo>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            let meta = entry.metadata().ok();
            entries.push(DirEntryInfo {
                name,
                is_dir: meta.as_ref().map(|m| m.is_dir()).unwrap_or(false),
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
            });
        }
        Ok(entries)
    }

    // ---- 杀死进程 ----

    pub fn kill_process(&self, name: &str) -> io::Result<()> {
        match self.shell {
            Shell::Pwsh => {
                self.run_ok("powershell", &["-Command", &format!("Stop-Process -Name '{}' -Force -ErrorAction SilentlyContinue", name)])?;
                Ok(())
            }
            Shell::Bash => {
                self.run_ok("pkill", &[name])?;
                Ok(())
            }
            Shell::Cmd => {
                self.run_ok("taskkill", &["/F", "/IM", &format!("{}.exe", name)])?;
                Ok(())
            }
        }
    }

    /// 杀死当前用户的所有进程
    pub fn kill_all_user_processes(&self) -> io::Result<()> {
        match self.shell {
            Shell::Pwsh => {
                let user = self.get_username();
                self.run_ok("powershell", &[
                    "-Command",
                    &format!("Get-Process | Where-Object {{ $_.UserName -eq '{}' }} | Stop-Process -Force", user),
                ])?;
                Ok(())
            }
            Shell::Bash => {
                let user = self.get_username();
                self.run_ok("pkill", &["-u", &user])?;
                Ok(())
            }
            Shell::Cmd => {
                self.run_ok("taskkill", &["/F", "/FI", "USERNAME eq %USERNAME%"])?;
                Ok(())
            }
        }
    }

    // ---- 权限 ----

    pub fn chmod(&self, path: &Path, mode: &str) -> io::Result<()> {
        match self.shell {
            Shell::Pwsh | Shell::Cmd => {
                let perm = match mode {
                    "777" => "F",
                    "755" => "RX",
                    "644" => "R",
                    "700" => "F",
                    _ => "R",
                };
                self.run_ok("icacls", &[&path.to_string_lossy(), "/grant", &format!("Everyone:({})", perm)])?;
                Ok(())
            }
            Shell::Bash => {
                self.run_ok("chmod", &[mode, &path.to_string_lossy()])?;
                Ok(())
            }
        }
    }

    pub fn chown(&self, path: &Path, owner: &str) -> io::Result<()> {
        match self.shell {
            Shell::Pwsh | Shell::Cmd => {
                self.run_ok("icacls", &[&path.to_string_lossy(), "/setowner", owner])?;
                Ok(())
            }
            Shell::Bash => {
                self.run_ok("chown", &[owner, &path.to_string_lossy()])?;
                Ok(())
            }
        }
    }

    // ---- 获取用户名 ----

    pub fn get_username(&self) -> String {
        match self.shell {
            Shell::Pwsh => std::env::var("USERNAME").unwrap_or_else(|_| "unknown".into()),
            Shell::Bash => std::env::var("USER").unwrap_or_else(|_| "unknown".into()),
            Shell::Cmd => std::env::var("USERNAME").unwrap_or_else(|_| "unknown".into()),
        }
    }

    // ---- 当前目录 ----

    pub fn current_dir(&self) -> io::Result<PathBuf> {
        std::env::current_dir()
    }

    // ---- 后台进程 ----

    pub fn spawn_background(&self, program: &str, args: &[&str], log_path: &Path) -> io::Result<()> {
        if let Some(parent) = log_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        match self.shell {
            Shell::Bash => {
                let cmd = format!("{} {} > {} 2>&1 &", program, args.join(" "), log_path.display());
                self.run_ok("nohup", &["sh", "-c", &cmd])?;
            }
            _ => {
                // 通用：直接用 std::process 启动
                let _child = std::process::Command::new(program)
                    .args(args)
                    .stdout(std::fs::File::create(log_path)?)
                    .stderr(std::process::Stdio::piped())
                    .spawn()?;
            }
        }
        Ok(())
    }
}

// =============================================================================
// 数据结构
// =============================================================================

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub exists: bool,
    pub is_dir: bool,
    pub is_file: bool,
    pub size: u64,
    pub readonly: bool,
}

impl FileInfo {
    pub fn not_found() -> Self {
        Self { exists: false, is_dir: false, is_file: false, size: 0, readonly: false }
    }

    pub fn kind_str(&self) -> &str {
        if !self.exists { "Air" }
        else if self.is_dir { "Tree" }
        else { "Blob" }
    }
}

#[derive(Debug, Clone)]
pub struct DirEntryInfo {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_returns_shell() {
        let s = Shell::detect();
        assert!(matches!(s, Shell::Pwsh | Shell::Bash | Shell::Cmd));
    }

    #[test]
    fn runner_username_not_empty() {
        let runner = CommandRunner::new(Shell::Pwsh);
        assert!(!runner.get_username().is_empty());
    }

    #[test]
    fn file_operations() {
        let runner = CommandRunner::new(Shell::Pwsh);
        let tmp = std::env::temp_dir().join("mccli_test_shell.txt");

        // Write
        runner.write_file(&tmp, "hello world").unwrap();
        assert!(tmp.exists());

        // Read
        let content = runner.read_file(&tmp).unwrap();
        assert!(content.contains("hello"));

        // Stat
        let info = runner.stat_path(&tmp).unwrap();
        assert!(info.exists);
        assert!(info.is_file);

        // Delete
        runner.delete_path(&tmp).unwrap();
        assert!(!tmp.exists());
    }
}
