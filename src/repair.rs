use chrono::Local;
use std::{
    collections::HashSet,
    fs, io,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{Duration, Instant},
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
    if mysql_running()? {
        return Err("O MySQL/MariaDB está em execução. Pare o MySQL no painel do XAMPP e tente novamente. Nenhum processo será encerrado à força.".into());
    }
    Ok(())
}

pub fn mysql_running() -> RepairResult<bool> {
    let out = run("tasklist.exe", &["/FO", "CSV", "/NH"])?;
    if !out.status.success() {
        return Err("Não foi possível consultar os processos. Nenhum arquivo foi alterado.".into());
    }
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    Ok(["\"mysqld.exe\"", "\"mariadbd.exe\""]
        .iter()
        .any(|name| text.contains(name)))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MysqlIssue {
    Aria,
    Innodb,
    Port,
    Permission,
    Healthy,
    MissingTablespace,
    Unknown,
}

#[derive(Debug)]
pub struct MysqlDiagnosis {
    pub issue: MysqlIssue,
    pub old_tablespaces: bool,
}

impl MysqlDiagnosis {
    pub fn message(&self) -> &'static str {
        match self.issue {
            MysqlIssue::Aria => {
                "Falha de recuperação Aria identificada. É possível tentar recuperar as tabelas Aria em uma cópia completa, preservando a original."
            }
            MysqlIssue::Innodb => {
                "Inconsistência InnoDB identificada. O reparo automático foi bloqueado. Preserve a data completa e recupere por exportação SQL em ambiente isolado. Não substitua ibdata1 ou logs InnoDB."
            }
            MysqlIssue::Port => {
                "A última tentativa indica conflito de porta. Confira o processo que usa a porta configurada; os arquivos do banco não precisam ser reconstruídos."
            }
            MysqlIssue::Permission => {
                "A última tentativa indica acesso negado aos arquivos. Confira permissões e bloqueios de antivírus; nenhum arquivo do banco será substituído."
            }
            MysqlIssue::Healthy => {
                "A última tentativa registrada iniciou ou encerrou normalmente. Não há falha reconhecida que justifique reparo automático."
            }
            MysqlIssue::MissingTablespace => {
                "Há referências InnoDB a arquivos de tabelas ausentes. Isso exige diagnóstico e restauração específicos; o reparo automático foi bloqueado."
            }
            MysqlIssue::Unknown => {
                "O último início não contém uma falha reconhecida para reparo automático. Consulte o log completo; nenhum arquivo do banco será substituído."
            }
        }
    }
}

// Diagnose only the latest startup. Old errors must not trigger a new repair.
fn classify_log(text: &str) -> MysqlDiagnosis {
    let lower = text.to_lowercase();
    let session = lower
        .rfind("starting mariadb")
        .or_else(|| lower.rfind("starting mysql"))
        .map(|offset| &lower[offset..]);
    let Some(session) = session else {
        return MysqlDiagnosis {
            issue: MysqlIssue::Unknown,
            old_tablespaces: false,
        };
    };
    let old_tablespaces = session.contains("could not find a valid tablespace")
        || session.contains("cannot open datafile");
    let innodb_damage = session.lines().any(|line| {
        line.contains("innodb")
            && (line.contains("[error]")
                && (line.contains("log sequence number") && line.contains("in the future")
                    || line.contains("corrupt")
                    || line.contains("plugin initialization aborted")
                    || line.contains("cannot continue operation"))
                || line.contains("assertion failure"))
    });
    let issue = if innodb_damage {
        MysqlIssue::Innodb
    } else if session.contains("10048")
        || session.contains("address already in use")
        || session.contains("another mysqld server running on port")
    {
        MysqlIssue::Port
    } else if session.contains("permission denied")
        || session.contains("access is denied")
        || session.contains("errcode: 13")
    {
        MysqlIssue::Permission
    } else if session.contains("aria recovery failed")
        || session.contains("aria engine: log initialization failed")
        || session.contains("plugin 'aria' registration as a storage engine failed")
    {
        MysqlIssue::Aria
    } else if session.contains("ready for connections") || session.contains("shutdown complete") {
        MysqlIssue::Healthy
    } else if old_tablespaces {
        MysqlIssue::MissingTablespace
    } else {
        MysqlIssue::Unknown
    };
    MysqlDiagnosis {
        issue,
        old_tablespaces,
    }
}

pub fn diagnose_mysql(root: &Path) -> RepairResult<MysqlDiagnosis> {
    validate_root(root)?;
    plain_metadata(root)?;
    plain_metadata(&root.join("mysql"))?;
    plain_metadata(&root.join("mysql/data"))?;
    validate_data_paths(root)?;
    let path = root.join("mysql/data/mysql_error.log");
    let meta = plain_metadata(&path)?;
    if !meta.is_file() {
        return Err("mysql_error.log não é um arquivo comum.".into());
    }
    let mut input =
        fs::File::open(&path).map_err(|e| err("Não foi possível abrir mysql_error.log", e))?;
    input
        .seek(SeekFrom::Start(meta.len().saturating_sub(2 * 1024 * 1024)))
        .map_err(|e| err("Não foi possível ler o fim do log", e))?;
    let mut bytes = Vec::new();
    input
        .take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| err("Não foi possível ler o log", e))?;
    Ok(classify_log(&String::from_utf8_lossy(&bytes)))
}

// This recovery supports one self-contained XAMPP data directory only.
fn validate_data_paths(root: &Path) -> RepairResult<()> {
    fn normalized(path: &Path) -> String {
        path.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    }
    let expected = normalized(&root.join("mysql/data"));
    for config in [
        root.join("mysql/bin/my.ini"),
        root.join("mysql/data/my.ini"),
    ] {
        if !config.exists() {
            continue;
        }
        plain_metadata(&config)?;
        let text =
            fs::read_to_string(&config).map_err(|e| err("Falha ao ler configuração MySQL", e))?;
        let mut server = false;
        for raw in text.lines() {
            let line = raw.trim();
            if line.starts_with('!') {
                return Err(
                    "Configuração com !include não é suportada pelo reparo automático.".into(),
                );
            }
            if line.starts_with('[') {
                server = line.eq_ignore_ascii_case("[mysqld]")
                    || line.eq_ignore_ascii_case("[server]")
                    || line.to_lowercase().starts_with("[mariadb")
                    || line.to_lowercase().starts_with("[mysqld-");
                continue;
            }
            if !server || line.starts_with(['#', ';']) {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().to_lowercase().replace('-', "_");
                if [
                    "datadir",
                    "innodb_data_home_dir",
                    "innodb_log_group_home_dir",
                    "aria_log_dir_path",
                ]
                .contains(&key.as_str())
                {
                    let value = value.trim().trim_matches(['\'', '"']);
                    if normalized(Path::new(value)) != expected {
                        return Err(format!(
                            "Configuração {key} aponta para caminho diferente de mysql/data. Reparo automático bloqueado; nenhuma configuração será reescrita."
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn find_aria_tables(path: &Path, tables: &mut Vec<PathBuf>) -> RepairResult<()> {
    for entry in entries(path)? {
        let meta = plain_metadata(&entry.path())?;
        if meta.is_dir() {
            find_aria_tables(&entry.path(), tables)?;
        } else if meta.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("MAI"))
        {
            tables.push(entry.path());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AriaAction {
    Recover,
    Normalize,
    Check,
}

fn run_aria(tool: &Path, data: &Path, table: &Path, action: AriaAction) -> RepairResult<()> {
    let mut command = hidden_command(&tool.to_string_lossy());
    command
        .arg("--no-defaults")
        .arg(format!("--datadir={}", data.display()));
    match action {
        AriaAction::Recover => {
            command.args(["--safe-recover", "--page_buffer_size=67108864"]);
        }
        AriaAction::Normalize => {
            command.arg("--zerofill");
        }
        AriaAction::Check => {
            command.args(["--check", "--read-only"]);
        }
    }
    let output = command
        .arg(table)
        .output()
        .map_err(|e| err("Não foi possível executar aria_chk", e))?;
    if !output.status.success() {
        return Err(format!(
            "aria_chk falhou ({action:?}) em {}:\n{}\n{}",
            table.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn aria_log_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    name == "aria_log_control"
        || name
            .strip_prefix("aria_log.")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

// Only known Aria failures have an automatic recovery. Never mix backup/ and data/.
pub fn repair_mysql(
    root: &Path,
    log: &mut impl FnMut(String),
    guard: &impl Fn() -> RepairResult<()>,
) -> RepairResult<()> {
    for path in [
        root.join("mysql/bin/mysqld.exe"),
        root.join("mysql/bin/my.ini"),
    ] {
        if !plain_metadata(&path)?.is_file() {
            return Err(format!("Arquivo necessário ausente: {}", path.display()));
        }
    }
    let report = repair_mysql_with(root, log, guard, &mut |data, table, action| {
        run_aria(&root.join("mysql/bin/aria_chk.exe"), data, table, action)
    })?;
    guard()?;
    start_mysql(root, &report, log)
}

fn repair_mysql_with(
    root: &Path,
    log: &mut impl FnMut(String),
    guard: &impl Fn() -> RepairResult<()>,
    tool: &mut impl FnMut(&Path, &Path, AriaAction) -> RepairResult<()>,
) -> RepairResult<PathBuf> {
    guard()?;
    let diagnosis = diagnose_mysql(root)?;
    log(diagnosis.message().into());
    if diagnosis.issue != MysqlIssue::Aria {
        return Err("Nenhum reparo aplicado: apenas falhas Aria reconhecidas são recuperadas automaticamente.".into());
    }
    if diagnosis.old_tablespaces {
        log("Aviso: também existem referências a tablespaces antigos ausentes. A recuperação Aria não corrige esses resíduos InnoDB.".into());
    }
    let mysql = root.join("mysql");
    let data = mysql.join("data");
    plain_metadata(&mysql.join("bin"))?;
    if !plain_metadata(&mysql.join("bin/aria_chk.exe"))?.is_file() {
        return Err("aria_chk.exe não foi encontrado nesta instalação.".into());
    }
    let mut originals = Vec::new();
    find_aria_tables(&data, &mut originals)?;
    if originals.is_empty() {
        return Err("Nenhuma tabela Aria encontrada. Nenhum arquivo alterado.".into());
    }
    let id = Local::now().format("%d-%m-%y_%H-%M-%S_%f").to_string();
    let old = mysql.join(format!("data_old_{id}"));
    let stage = mysql.join(format!("data_preparacao_{id}"));
    let report = mysql.join(format!("recovery_aria_{id}"));
    if old.exists() || stage.exists() || report.exists() {
        return Err("Destino de recuperação já existe. Nenhum arquivo alterado.".into());
    }
    log(format!(
        "Criando cópia completa e verificando bytes: {}",
        stage.display()
    ));
    let prepared = (|| -> RepairResult<()> {
        copy_verified(&data, &stage)?;
        guard()?;
        // The real installation stays unchanged throughout repairs and checks.
        for original in &originals {
            guard()?;
            let relative = original
                .strip_prefix(&data)
                .map_err(|e| err("Tabela fora da data", e))?;
            let table = stage.join(relative);
            log(format!("Recuperando e verificando: {}", relative.display()));
            for action in [
                AriaAction::Recover,
                AriaAction::Normalize,
                AriaAction::Check,
            ] {
                tool(&stage, &table, action)?;
            }
        }
        let preserved = report.join("aria_original");
        fs::create_dir(&report).map_err(|e| err("Falha ao criar pasta de diagnóstico", e))?;
        fs::create_dir(&preserved).map_err(|e| err("Falha ao preservar logs Aria", e))?;
        for entry in entries(&stage)? {
            if aria_log_file(&entry.path()) {
                plain_metadata(&entry.path())?;
                fs::rename(entry.path(), preserved.join(entry.file_name()))
                    .map_err(|e| err("Falha ao preservar controle/log Aria", e))?;
            }
        }
        guard()?;
        Ok(())
    })();
    if let Err(e) = prepared {
        return Err(format!(
            "{e}\nA data original permanece intacta. Cópia de trabalho preservada em {}. Não a ative manualmente.",
            stage.display()
        ));
    }
    fs::rename(&data, &old)
        .map_err(|e| err("Falha ao preservar original; data não foi substituída", e))?;
    if let Err(e) = fs::rename(&stage, &data) {
        return match fs::rename(&old, &data) {
            Ok(()) => Err(format!(
                "Ativação falhou: {e}. A data original foi restaurada."
            )),
            Err(rollback) => Err(format!(
                "Ativação falhou: {e}; restauração falhou: {rollback}. NÃO inicie MySQL. Original: {}",
                old.display()
            )),
        };
    }
    log(format!(
        "Recuperação offline Aria concluída: {} tabelas verificadas.",
        originals.len()
    ));
    log(format!("Cópia completa original: {}", old.display()));
    log(format!(
        "Controle/logs Aria preservados: {}",
        report.display()
    ));
    log("Verificação offline Aria aprovada. Nenhum arquivo InnoDB foi substituído por arquivos de backup. A integridade lógica completa deve ser conferida após o início.".into());
    Ok(report)
}

fn start_mysql(root: &Path, report: &Path, log: &mut impl FnMut(String)) -> RepairResult<()> {
    let log_path = root.join("mysql/data/mysql_error.log");
    plain_metadata(&log_path)?;
    let before = fs::metadata(&log_path)
        .map_err(|e| err("Falha ao ler tamanho do log", e))?
        .len();
    let output = fs::OpenOptions::new()
        .append(true)
        .open(&log_path)
        .map_err(|e| err("Falha ao abrir registro de inicialização", e))?;
    let stderr = output
        .try_clone()
        .map_err(|e| err("Falha ao preparar registro", e))?;
    log("Iniciando MySQL com a configuração da instalação selecionada...".into());
    let mut child = hidden_command(&root.join("mysql/bin/mysqld.exe").to_string_lossy())
        .arg(format!(
            "--defaults-file={}",
            root.join("mysql/bin/my.ini").display()
        ))
        .args(["--standalone", "--console"])
        .current_dir(root.join("mysql/bin"))
        .stdout(output)
        .stderr(stderr)
        .stdin(std::process::Stdio::null())
        .spawn()
        .map_err(|e| {
            err(
                "Aria recuperado, mas não foi possível iniciar MySQL. Original preservada",
                e,
            )
        })?;
    let started = Instant::now();
    loop {
        // This handle belongs exclusively to the process just launched. Never kill other servers.
        let exited = child
            .try_wait()
            .map_err(|e| err("Falha ao consultar processo iniciado", e))?;
        let bytes = read_log_since(&log_path, before)?;
        if let Some(status) = exited {
            let _ = fs::write(report.join("inicio_mysql.log"), &bytes);
            return Err(format!(
                "Aria recuperado, mas MySQL encerrou com {status}. Consulte {}. A original foi preservada; não houve retorno automático porque o servidor pode ter gravado dados.",
                log_path.display()
            ));
        }
        if startup_ready(&bytes) {
            fs::write(report.join("inicio_mysql.log"), &bytes)
                .map_err(|e| err("Servidor iniciou, mas falhou ao salvar relatório", e))?;
            log(format!(
                "MySQL iniciou e informou 'ready for connections' (PID {}). Confira os bancos pelo XAMPP. A inicialização não comprova integridade lógica completa.",
                child.id()
            ));
            return Ok(());
        }
        if started.elapsed() >= Duration::from_secs(30) {
            let _ = fs::write(report.join("inicio_mysql.log"), &bytes);
            return Err(format!(
                "MySQL (PID {}) permanece em execução, mas não confirmou prontidão em 30 segundos. Não inicie outra instância. Consulte {}.",
                child.id(),
                log_path.display()
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn read_log_since(path: &Path, offset: u64) -> RepairResult<Vec<u8>> {
    let mut file = fs::File::open(path).map_err(|e| err("Falha ao ler início do MySQL", e))?;
    let length = file
        .metadata()
        .map_err(|e| err("Falha ao consultar log", e))?
        .len();
    file.seek(SeekFrom::Start(
        offset
            .min(length)
            .max(length.saturating_sub(2 * 1024 * 1024)),
    ))
    .map_err(|e| err("Falha ao posicionar leitura do log", e))?;
    let mut bytes = Vec::new();
    file.take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| err("Falha ao ler log", e))?;
    Ok(bytes)
}

fn startup_ready(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes).to_lowercase();
    match (
        text.rfind("ready for connections"),
        text.rfind("aborting"),
        text.rfind("shutdown complete"),
    ) {
        (Some(ready), abort, shutdown) => {
            abort.is_none_or(|pos| pos < ready) && shutdown.is_none_or(|pos| pos < ready)
        }
        _ => false,
    }
}

fn key(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

// Core accepts a guard so tests can exercise every filesystem step without real services.
pub fn repair_mysql_simple(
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
    const START: &str = "2026-12-30 8:12:56 0 [Note] Starting MariaDB 10.4.32\n";
    const ARIA: &str = "[ERROR] Aria recovery failed\n[ERROR] Failed to initialize plugins\n";

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "xampp-repair-test-{}-{}",
                std::process::id(),
                Local::now().timestamp_nanos_opt().unwrap()
            ));
            for dir in [
                "mysql/data/app/nested",
                "mysql/data/mysql",
                "mysql/backup/mysql",
                "mysql/bin",
            ] {
                fs::create_dir_all(root.join(dir)).unwrap();
            }
            for (p, content) in [
                ("xampp-control.exe", "fixture"),
                ("mysql/bin/aria_chk.exe", "fixture"),
                ("mysql/data/ibdata1", "original-ibdata"),
                ("mysql/data/ib_logfile0", "original-redo"),
                ("mysql/data/ib_logfile1", "original-redo-1"),
                ("mysql/data/mysql/db.MAI", "damaged-index"),
                ("mysql/data/mysql/db.MAD", "original-records"),
                ("mysql/data/app/nested/table.ibd", "app-records"),
                ("mysql/data/aria_log_control", "old-control"),
                ("mysql/data/aria_log.00000001", "old-aria"),
                ("mysql/data/aria_log.notes", "keep-this-file"),
                ("mysql/data/custom.txt", "custom-file"),
                ("mysql/backup/ibdata1", "incompatible"),
                ("mysql/backup/ib_logfile0", "incompatible"),
                ("mysql/backup/mysql/db.MAI", "incompatible"),
            ] {
                fs::write(root.join(p), content).unwrap();
            }
            fs::write(
                root.join("mysql/data/mysql_error.log"),
                format!("{START}{ARIA}"),
            )
            .unwrap();
            Self(root)
        }
        fn original(&self) -> String {
            fs::read_to_string(self.0.join("mysql/data/mysql/db.MAI")).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn mock_tool(_: &Path, table: &Path, action: AriaAction) -> RepairResult<()> {
        if action == AriaAction::Recover {
            fs::write(table, "recovered").unwrap();
        }
        Ok(())
    }
    fn run_mock(f: &Fixture) -> RepairResult<()> {
        repair_mysql_with(&f.0, &mut |_| {}, &|| Ok(()), &mut mock_tool).map(|_| ())
    }
    fn matching(root: &Path, prefix: &str) -> Vec<PathBuf> {
        entries(&root.join("mysql"))
            .unwrap()
            .into_iter()
            .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
            .map(|e| e.path())
            .collect()
    }

    #[test]
    fn latest_startup_supersedes_historical_aria_error() {
        assert_eq!(
            classify_log(&format!("{START}{ARIA}{START}ready for connections")).issue,
            MysqlIssue::Healthy
        );
    }
    #[test]
    fn no_start_marker_never_repairs() {
        assert_eq!(classify_log(ARIA).issue, MysqlIssue::Unknown);
    }

    #[test]
    fn startup_validation_rejects_aborted_or_stopped_server() {
        assert!(startup_ready(b"Starting MariaDB\nready for connections"));
        assert!(!startup_ready(b"Starting MariaDB\nServer socket created"));
        assert!(!startup_ready(b"ready for connections\nAborting"));
        assert!(!startup_ready(b"ready for connections\nShutdown complete"));
    }

    #[test]
    fn startup_validation_does_not_read_previous_ready_message() {
        let f = Fixture::new();
        let path = f.0.join("mysql/data/mysql_error.log");
        fs::write(&path, "old ready for connections\n").unwrap();
        let before = fs::metadata(&path).unwrap().len();
        use std::io::Write;
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"Starting MariaDB\nAborting")
            .unwrap();
        assert!(!startup_ready(&read_log_since(&path, before).unwrap()));
    }
    #[test]
    fn recognizes_targeted_failures() {
        for (message, expected) in [
            (ARIA, MysqlIssue::Aria),
            ("Aria engine: log initialization failed", MysqlIssue::Aria),
            (
                "[ERROR] InnoDB: Page [page id: space=0] log sequence number 99 is in the future!",
                MysqlIssue::Innodb,
            ),
            (
                "[ERROR] InnoDB: Database page corruption",
                MysqlIssue::Innodb,
            ),
            ("[ERROR] Bind error 10048", MysqlIssue::Port),
            ("[ERROR] Permission denied", MysqlIssue::Permission),
            (
                "[ERROR] Could not find a valid tablespace",
                MysqlIssue::MissingTablespace,
            ),
            (
                "[ERROR] Could not open mysql.plugin table",
                MysqlIssue::Unknown,
            ),
        ] {
            assert_eq!(
                classify_log(&format!("{START}{message}")).issue,
                expected,
                "{message}"
            );
        }
    }
    #[test]
    fn innodb_damage_blocks_even_when_aria_also_failed() {
        let d = classify_log(&format!(
            "{START}{ARIA}[ERROR] InnoDB: log sequence number 99 is in the future!"
        ));
        assert_eq!(d.issue, MysqlIssue::Innodb);
    }
    #[test]
    fn missing_old_tablespaces_are_reported_with_aria() {
        let d = classify_log(&format!(
            "{START}{ARIA}[ERROR] Could not find a valid tablespace"
        ));
        assert_eq!(d.issue, MysqlIssue::Aria);
        assert!(d.old_tablespaces);
    }
    #[test]
    fn preserves_entire_original_and_never_uses_standard_backup() {
        let f = Fixture::new();
        run_mock(&f).unwrap();
        let data = f.0.join("mysql/data");
        for (name, expected) in [
            ("ibdata1", "original-ibdata"),
            ("ib_logfile0", "original-redo"),
            ("ib_logfile1", "original-redo-1"),
            ("mysql/db.MAD", "original-records"),
            ("custom.txt", "custom-file"),
            ("app/nested/table.ibd", "app-records"),
            ("aria_log.notes", "keep-this-file"),
        ] {
            assert_eq!(fs::read_to_string(data.join(name)).unwrap(), expected);
        }
        assert_eq!(f.original(), "recovered");
        let old = matching(&f.0, "data_old_");
        assert_eq!(old.len(), 1);
        assert_eq!(
            fs::read_to_string(old[0].join("mysql/db.MAI")).unwrap(),
            "damaged-index"
        );
        assert!(old[0].join("aria_log_control").exists());
        assert!(!data.join("aria_log_control").exists());
        assert!(!data.join("aria_log.00000001").exists());
        let reports = matching(&f.0, "recovery_aria_");
        assert_eq!(
            fs::read_to_string(reports[0].join("aria_original/aria_log_control")).unwrap(),
            "old-control"
        );
    }
    #[test]
    fn unknown_or_innodb_logs_do_not_copy_or_run_tools() {
        for message in [
            "unknown failure",
            "[ERROR] InnoDB: page corrupt",
            "ready for connections",
        ] {
            let f = Fixture::new();
            fs::write(
                f.0.join("mysql/data/mysql_error.log"),
                format!("{START}{message}"),
            )
            .unwrap();
            assert!(
                repair_mysql_with(&f.0, &mut |_| {}, &|| Ok(()), &mut |_, _, _| panic!(
                    "tool must not run"
                ))
                .is_err()
            );
            assert!(matching(&f.0, "data_preparacao_").is_empty());
            assert_eq!(f.original(), "damaged-index");
        }
    }
    #[test]
    fn tool_failure_at_each_phase_preserves_original() {
        for failed in [
            AriaAction::Recover,
            AriaAction::Normalize,
            AriaAction::Check,
        ] {
            let f = Fixture::new();
            let result =
                repair_mysql_with(&f.0, &mut |_| {}, &|| Ok(()), &mut |_, table, action| {
                    if action == failed {
                        Err("fixture failure".into())
                    } else {
                        fs::write(table, "candidate-change").unwrap();
                        Ok(())
                    }
                });
            assert!(result.is_err());
            assert_eq!(f.original(), "damaged-index");
            assert!(matching(&f.0, "data_old_").is_empty());
        }
    }
    #[test]
    fn active_process_blocks_before_copy() {
        let f = Fixture::new();
        assert!(
            repair_mysql_with(&f.0, &mut |_| {}, &|| Err("active".into()), &mut mock_tool).is_err()
        );
        assert!(matching(&f.0, "data_preparacao_").is_empty());
    }
    #[test]
    fn process_start_during_copy_or_before_activation_preserves_original() {
        for fail_on in [2, 4] {
            let f = Fixture::new();
            let calls = std::cell::Cell::new(0);
            let result = repair_mysql_with(
                &f.0,
                &mut |_| {},
                &|| {
                    calls.set(calls.get() + 1);
                    if calls.get() >= fail_on {
                        Err("active".into())
                    } else {
                        Ok(())
                    }
                },
                &mut mock_tool,
            );
            assert!(result.is_err());
            assert_eq!(f.original(), "damaged-index");
            assert!(matching(&f.0, "data_old_").is_empty());
        }
    }
    #[test]
    fn missing_tool_and_missing_log_do_not_mutate_data() {
        for file in ["mysql/bin/aria_chk.exe", "mysql/data/mysql_error.log"] {
            let f = Fixture::new();
            fs::remove_file(f.0.join(file)).unwrap();
            assert!(run_mock(&f).is_err());
            assert_eq!(f.original(), "damaged-index");
        }
    }
    #[test]
    fn external_data_configuration_blocks_recovery() {
        let f = Fixture::new();
        fs::write(
            f.0.join("mysql/bin/my.ini"),
            "[mysqld]\ndatadir=D:/external/data",
        )
        .unwrap();
        assert!(run_mock(&f).unwrap_err().contains("caminho diferente"));
        assert_eq!(f.original(), "damaged-index");
    }
    #[test]
    fn verifies_all_aria_tables_recursively() {
        let f = Fixture::new();
        fs::write(f.0.join("mysql/data/bad.MAI"), "extra").unwrap();
        let mut checked = 0;
        repair_mysql_with(&f.0, &mut |_| {}, &|| Ok(()), &mut |_, _, action| {
            if action == AriaAction::Check {
                checked += 1;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(checked, 2);
    }
}

#[cfg(test)]
mod simple_tests {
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
        repair_mysql_simple(&f.0, &mut |_| {}, &|| Ok(())).unwrap();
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
        assert!(repair_mysql_simple(&f.0, &mut |_| {}, &|| Ok(())).is_err());
        assert!(f.0.join("mysql/data/app").is_dir());
        assert_eq!(entries(&f.0.join("mysql")).unwrap().len(), 2);
    }
    #[test]
    fn running_process_blocks_before_copy() {
        let f = Fixture::new();
        assert!(repair_mysql_simple(&f.0, &mut |_| {}, &|| Err("running".into())).is_err());
        assert_eq!(entries(&f.0.join("mysql")).unwrap().len(), 2);
    }
    #[test]
    fn process_started_during_copy_keeps_original() {
        let f = Fixture::new();
        let calls = std::cell::Cell::new(0);
        let result = repair_mysql_simple(&f.0, &mut |_| {}, &|| {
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
        assert!(repair_mysql_simple(&f.0, &mut |_| {}, &|| Ok(())).is_err());
        assert_eq!(
            fs::read_to_string(f.0.join("mysql/data/ibdata1")).unwrap(),
            "original"
        );
    }
}
