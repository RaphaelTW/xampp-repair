use chrono::Local;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub type RepairResult<T> = Result<T, String>;
fn err(context: &str, e: impl std::fmt::Display) -> String {
    format!("{context}: {e}")
}

pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}
fn run(program: &str, args: &[&str]) -> RepairResult<Output> {
    hidden_command(program)
        .args(args)
        .output()
        .map_err(|e| err("Não foi possível executar a verificação do Windows", e))
}

pub fn mysql_stopped() -> RepairResult<()> {
    let out = run("tasklist.exe", &["/FO", "CSV", "/NH"])?;
    if !out.status.success() {
        return Err("Não foi possível consultar os processos. Nenhum arquivo foi alterado.".into());
    }
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    if ["\"mysqld.exe\"", "\"mariadbd.exe\""]
        .iter()
        .any(|name| text.contains(name))
    {
        return Err("O MySQL/MariaDB está em execução. Pare o MySQL no painel do XAMPP e tente novamente. Nenhum processo será encerrado à força.".into());
    }
    Ok(())
}

pub fn repair_apache(log: &mut impl FnMut(String)) -> RepairResult<()> {
    let status = || -> RepairResult<String> {
        let out = run(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$ErrorActionPreference='Stop'; $s=Get-Service -Name WAS -ErrorAction SilentlyContinue; if($null -eq $s){'Missing'}else{$s.Status.ToString()}",
            ],
        )?;
        if !out.status.success() {
            return Err("Não foi possível consultar o serviço WAS.".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    match status()?.as_str() {
        "Missing" => {
            log("Apache: o serviço WAS não está instalado; não há WAS para parar.".into());
            return Ok(());
        }
        "Stopped" => {
            log("Apache: o serviço WAS já está parado.".into());
            return Ok(());
        }
        _ => {}
    }
    log(
        "Apache: executando net stop was /y (também para serviços dependentes, como IIS)...".into(),
    );
    let _out = run("net.exe", &["stop", "was", "/y"])?;
    if status()? != "Stopped" {
        return Err(
            "Não foi possível parar o WAS. Verifique se o programa foi aberto como administrador."
                .into(),
        );
    }
    log("Apache: WAS parado. Tente iniciar o Apache no painel do XAMPP.".into());
    Ok(())
}

fn plain_metadata(path: &Path) -> RepairResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| err(&format!("Não foi possível ler {}", path.display()), e))?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(format!(
                "Link ou junção não permitido no reparo: {}",
                path.display()
            ));
        }
    }
    if meta.file_type().is_symlink() {
        return Err(format!("Link não permitido: {}", path.display()));
    }
    Ok(meta)
}
fn entries(path: &Path) -> RepairResult<Vec<fs::DirEntry>> {
    fs::read_dir(path)
        .map_err(|e| err("Falha ao listar pasta", e))?
        .collect::<Result<Vec<_>, io::Error>>()
        .map_err(|e| err("Falha ao ler pasta", e))
}
fn key(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

fn copy_verified(source: &Path, dest: &Path) -> RepairResult<()> {
    let meta = plain_metadata(source)?;
    if meta.is_dir() {
        fs::create_dir(dest).map_err(|e| err(&format!("Falha ao criar {}", dest.display()), e))?;
        for entry in entries(source)? {
            copy_verified(&entry.path(), &dest.join(entry.file_name()))?;
        }
    } else if meta.is_file() {
        let mut input = fs::File::open(source).map_err(|e| err("Falha ao abrir origem", e))?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
            .map_err(|e| err("Falha ao criar cópia", e))?;
        let size =
            io::copy(&mut input, &mut output).map_err(|e| err("Falha ao copiar arquivo", e))?;
        output
            .sync_all()
            .map_err(|e| err("Falha ao gravar cópia no disco", e))?;
        if size != meta.len() {
            return Err(format!(
                "Arquivo alterado durante a cópia: {}",
                source.display()
            ));
        }
        drop(output);
        // Compare bytes rather than relying only on file lengths.
        use std::io::Read;
        let mut a = fs::File::open(source).map_err(|e| err("Falha ao verificar origem", e))?;
        let mut b = fs::File::open(dest).map_err(|e| err("Falha ao verificar cópia", e))?;
        let mut ba = [0u8; 65536];
        let mut bb = [0u8; 65536];
        loop {
            let n = a
                .read(&mut ba)
                .map_err(|e| err("Falha na verificação", e))?;
            if n == 0 {
                if b.read(&mut bb[..1])
                    .map_err(|e| err("Falha na verificação", e))?
                    != 0
                {
                    return Err("Cópia com tamanho diferente.".into());
                }
                break;
            }
            b.read_exact(&mut bb[..n])
                .map_err(|e| err("Cópia incompleta", e))?;
            if ba[..n] != bb[..n] {
                return Err(format!("Cópia divergente: {}", source.display()));
            }
        }
    } else {
        return Err(format!(
            "Tipo de arquivo não suportado: {}",
            source.display()
        ));
    }
    Ok(())
}

pub fn validate_root(root: &Path) -> RepairResult<()> {
    if !root.join("xampp-control.exe").is_file() {
        return Err("Selecione a pasta principal do XAMPP, onde fica xampp-control.exe.".into());
    }
    Ok(())
}

// Core accepts a guard so tests can exercise every filesystem step without real services.
pub fn repair_mysql(
    root: &Path,
    log: &mut impl FnMut(String),
    guard: &impl Fn() -> RepairResult<()>,
) -> RepairResult<()> {
    validate_root(root)?;
    let mysql = root.join("mysql");
    plain_metadata(root)?;
    plain_metadata(&mysql)?;
    let data = mysql.join("data");
    let backup = mysql.join("backup");
    if !plain_metadata(&data)?.is_dir() || !plain_metadata(&backup)?.is_dir() {
        return Err("As pastas mysql\\data e mysql\\backup precisam existir.".into());
    }
    if !plain_metadata(&data.join("ibdata1"))?.is_file() {
        return Err("O ibdata1 original não foi encontrado.".into());
    }
    if !plain_metadata(&backup.join("mysql"))?.is_dir() {
        return Err("O backup precisa conter a pasta mysql.".into());
    }
    guard()?;
    let id = Local::now().format("%d-%m-%y_%H-%M-%S_%f").to_string();
    let old = mysql.join(format!("data_old_{id}"));
    let stage = mysql.join(format!("data_preparacao_{id}"));
    if old.exists() || stage.exists() {
        return Err("Já existe uma pasta com o nome de recuperação. Tente novamente.".into());
    }
    fs::create_dir(&stage).map_err(|e| err("Não foi possível criar a pasta de preparação", e))?;
    log(format!("Preparação: {}", stage.display()));
    let prepare = (|| -> RepairResult<()> {
        let mut backup_dirs = HashSet::new();
        for entry in entries(&backup)? {
            if key(&entry.path()) == "ibdata1" {
                continue;
            }
            let meta = plain_metadata(&entry.path())?;
            if meta.is_dir() {
                backup_dirs.insert(key(&entry.path()));
            }
            log(format!(
                "Backup → nova data: {}",
                entry.file_name().to_string_lossy()
            ));
            copy_verified(&entry.path(), &stage.join(entry.file_name()))?;
        }
        for entry in entries(&data)? {
            let meta = plain_metadata(&entry.path())?;
            if meta.is_dir() && !backup_dirs.contains(&key(&entry.path())) {
                log(format!(
                    "Banco original → nova data: {}",
                    entry.file_name().to_string_lossy()
                ));
                copy_verified(&entry.path(), &stage.join(entry.file_name()))?;
            }
        }
        log("Copiando e verificando o ibdata1 original...".into());
        copy_verified(&data.join("ibdata1"), &stage.join("ibdata1"))?;
        guard()?;
        Ok(())
    })();
    if let Err(e) = prepare {
        return Err(format!(
            "{e}\nA pasta data original foi preservada. Preparação incompleta mantida em {}. Com o MySQL parado, ela pode ser removida manualmente.",
            stage.display()
        ));
    }
    log(format!("Renomeando data para {}", old.display()));
    fs::rename(&data, &old).map_err(|e| err("Não foi possível renomear data. A original continua no lugar; a preparação foi mantida", e))?;
    if let Err(e) = fs::rename(&stage, &data) {
        return match fs::rename(&old, &data) {
            Ok(()) => Err(format!(
                "Falha ao ativar nova data: {e}. A pasta original foi restaurada. Preparação: {}",
                stage.display()
            )),
            Err(rollback) => Err(format!(
                "Falha ao ativar nova data: {e}. Falha ao restaurar: {rollback}. NÃO inicie o MySQL. Restaure {} para {}. Preparação: {}",
                old.display(),
                data.display(),
                stage.display()
            )),
        };
    }
    log(format!(
        "MySQL: arquivos preparados. Original preservada em {}",
        old.display()
    ));
    log("Tente iniciar o MySQL no painel do XAMPP. O programa não verifica a integridade lógica dos bancos.".into());
    Ok(())
}

pub fn settings_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("XamppRepair")
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "xampp-repair-test-{}-{}",
                std::process::id(),
                Local::now().timestamp_nanos_opt().unwrap()
            ));
            fs::create_dir_all(root.join("mysql/data/app/nested")).unwrap();
            fs::create_dir_all(root.join("mysql/data/mysql")).unwrap();
            fs::create_dir_all(root.join("mysql/backup/mysql")).unwrap();
            fs::write(root.join("xampp-control.exe"), "fixture").unwrap();
            for (p, v) in [
                ("data/ibdata1", "original"),
                ("data/mysql/system", "old"),
                ("data/app/nested/table.ibd", "table"),
                ("data/ignored.log", "ignored"),
                ("backup/ibdata1", "wrong"),
                ("backup/mysql/system", "fresh"),
                ("backup/my.ini", "config"),
                ("backup/aria_log_control", "aria"),
            ] {
                fs::write(root.join("mysql").join(p), v).unwrap();
            }
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn restores_exact_selection_and_keeps_original() {
        let f = Fixture::new();
        repair_mysql(&f.0, &mut |_| {}, &|| Ok(())).unwrap();
        let d = f.0.join("mysql/data");
        assert_eq!(fs::read_to_string(d.join("ibdata1")).unwrap(), "original");
        assert_eq!(fs::read_to_string(d.join("mysql/system")).unwrap(), "fresh");
        assert_eq!(
            fs::read_to_string(d.join("app/nested/table.ibd")).unwrap(),
            "table"
        );
        assert_eq!(fs::read_to_string(d.join("my.ini")).unwrap(), "config");
        assert!(!d.join("ignored.log").exists());
        let old = entries(&f.0.join("mysql"))
            .unwrap()
            .into_iter()
            .find(|e| key(&e.path()).starts_with("data_old_"))
            .unwrap()
            .path();
        assert_eq!(fs::read_to_string(old.join("mysql/system")).unwrap(), "old");
        assert!(old.join("ignored.log").exists());
    }
    #[test]
    fn missing_source_does_not_rename_original() {
        let f = Fixture::new();
        fs::remove_file(f.0.join("mysql/data/ibdata1")).unwrap();
        assert!(repair_mysql(&f.0, &mut |_| {}, &|| Ok(())).is_err());
        assert!(f.0.join("mysql/data/app").is_dir());
        assert_eq!(entries(&f.0.join("mysql")).unwrap().len(), 2);
    }
    #[test]
    fn running_process_blocks_before_copy() {
        let f = Fixture::new();
        assert!(repair_mysql(&f.0, &mut |_| {}, &|| Err("running".into())).is_err());
        assert_eq!(entries(&f.0.join("mysql")).unwrap().len(), 2);
    }
    #[test]
    fn process_started_during_copy_keeps_original() {
        let f = Fixture::new();
        let calls = std::cell::Cell::new(0);
        let result = repair_mysql(&f.0, &mut |_| {}, &|| {
            calls.set(calls.get() + 1);
            if calls.get() > 1 {
                Err("running".into())
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        assert_eq!(
            fs::read_to_string(f.0.join("mysql/data/mysql/system")).unwrap(),
            "old"
        );
        assert!(
            !entries(&f.0.join("mysql"))
                .unwrap()
                .iter()
                .any(|e| key(&e.path()).starts_with("data_old_"))
        );
    }
    #[test]
    fn copy_collision_keeps_original() {
        let f = Fixture::new();
        fs::write(f.0.join("mysql/backup/app"), "conflict").unwrap();
        assert!(repair_mysql(&f.0, &mut |_| {}, &|| Ok(())).is_err());
        assert_eq!(
            fs::read_to_string(f.0.join("mysql/data/ibdata1")).unwrap(),
            "original"
        );
    }
}
