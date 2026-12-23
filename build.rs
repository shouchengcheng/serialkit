use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const YY_THUNKS_VERSION: &str = "1.2.3";
const YY_THUNKS_DEFAULT_URL: &str =
    "https://github.com/Chuyu-Team/YY-Thunks/releases/download/v1.2.3/YY-Thunks-Objs.zip";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=YY_THUNKS");
    println!("cargo:rerun-if-env-changed=YY_THUNKS_URL");
    println!("cargo:rerun-if-env-changed=SERIALKIT_SKIP_WIN7_THUNKS");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    if env::var("SERIALKIT_SKIP_WIN7_THUNKS").as_deref() == Ok("1") {
        println!(
            "cargo:warning=SERIALKIT_SKIP_WIN7_THUNKS=1: 已跳过 YY-Thunks，产物可能无法在 Windows 7 运行"
        );
        return;
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok(other) => {
            println!("cargo:warning=架构 {other} 不支持 Windows 7，跳过 YY-Thunks");
            return;
        }
        Err(_) => return,
    };

    let obj = resolve_yy_thunks_obj(arch);
    println!("cargo:rustc-link-arg={}", obj.display());
}

fn resolve_yy_thunks_obj(arch: &str) -> PathBuf {
    if let Ok(custom) = env::var("YY_THUNKS") {
        let path = PathBuf::from(&custom);
        if let Some(found) = find_win7_obj(&path, arch) {
            return found;
        }
        panic!(
            "环境变量 YY_THUNKS={custom} 下未找到 YY_Thunks_for_Win7.obj（期望 objs/{arch}/YY_Thunks_for_Win7.obj 或直接指向 .obj 文件）"
        );
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let cache_dir = out_dir.join(format!("yy-thunks-{YY_THUNKS_VERSION}"));
    if let Some(found) = find_win7_obj(&cache_dir, arch) {
        return found;
    }

    let url = env::var("YY_THUNKS_URL").unwrap_or_else(|_| YY_THUNKS_DEFAULT_URL.to_string());
    let zip_path = out_dir.join(format!("YY-Thunks-Objs-{YY_THUNKS_VERSION}.zip"));
    if !zip_path.is_file() {
        download_file(&url, &zip_path);
    }

    extract_zip(&zip_path, &cache_dir);
    find_win7_obj(&cache_dir, arch).unwrap_or_else(|| {
        panic!(
            "解压 {} 后未找到 objs/{arch}/YY_Thunks_for_Win7.obj",
            zip_path.display()
        )
    })
}

fn find_win7_obj(base: &Path, arch: &str) -> Option<PathBuf> {
    if base.is_file() {
        return Some(base.to_path_buf());
    }
    let candidates = [
        base.join("objs").join(arch).join("YY_Thunks_for_Win7.obj"),
        base.join("Objs").join(arch).join("YY_Thunks_for_Win7.obj"),
        base.join(arch).join("YY_Thunks_for_Win7.obj"),
        base.join("YY_Thunks_for_Win7.obj"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn download_file(url: &str, dest: &Path) {
    let part = dest.with_extension("zip.part");
    let _ = fs::remove_file(&part);

    let status = Command::new("curl")
        .args(["-fL", "--retry", "3", "-o"])
        .arg(&part)
        .arg(url)
        .status();

    match status {
        Ok(s) if s.success() => {
            fs::rename(&part, dest).unwrap_or_else(|e| {
                panic!("重命名下载文件 {} 失败: {e}", dest.display());
            });
        }
        Ok(s) => {
            let _ = fs::remove_file(&part);
            panic!(
                "下载 YY-Thunks 失败（exit={s}，URL={url}）。\
                 离线环境可手动下载 YY-Thunks-Objs.zip 解压后设置环境变量 YY_THUNKS=<目录>，\
                 或设置 YY_THUNKS_URL=<镜像地址>，或设置 SERIALKIT_SKIP_WIN7_THUNKS=1 跳过 Win7 兼容。"
            );
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            panic!(
                "调用 curl 下载 YY-Thunks 失败（{e}）。\
                 请手动下载 YY-Thunks-Objs.zip 解压后设置环境变量 YY_THUNKS=<目录>。"
            );
        }
    }
}

fn extract_zip(zip_path: &Path, dest_dir: &Path) {
    fs::create_dir_all(dest_dir).unwrap_or_else(|e| {
        panic!("创建目录 {} 失败: {e}", dest_dir.display());
    });

    if let Ok(status) = Command::new("tar")
        .arg("-xf")
        .arg(zip_path)
        .arg("-C")
        .arg(dest_dir)
        .status()
    {
        if status.success() {
            return;
        }
    }

    let zip_escaped = zip_path.to_string_lossy().replace('\'', "''");
    let dest_escaped = dest_dir.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!(
        "Expand-Archive -LiteralPath '{zip_escaped}' -DestinationPath '{dest_escaped}' -Force"
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .status()
        .unwrap_or_else(|e| {
            panic!(
                "解压 {} 失败（tar 与 PowerShell 均不可用：{e}）。\
                 请手动解压并设置环境变量 YY_THUNKS=<目录>。",
                zip_path.display()
            )
        });

    if !status.success() {
        panic!(
            "解压 {} 失败（exit={status}）。请手动解压并设置环境变量 YY_THUNKS=<目录>。",
            zip_path.display()
        );
    }
}
