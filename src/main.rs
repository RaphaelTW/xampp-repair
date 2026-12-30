#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod repair;
use chrono::Local;
use eframe::egui;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

enum Event {
    Log(String),
    Done(bool),
}
struct App {
    path: String,
    apache: bool,
    mysql: bool,
    simple_mysql: bool,
    busy: bool,
    lines: Vec<String>,
    rx: Option<Receiver<Event>>,
    result: Option<bool>,
    log_path: Option<PathBuf>,
    _instance: fs::File,
}
impl App {
    fn new(instance: fs::File) -> Self {
        let saved =
            fs::read_to_string(repair::settings_dir().join("xampp-path.txt")).unwrap_or_default();
        let path = if PathBuf::from(saved.trim())
            .join("xampp-control.exe")
            .is_file()
        {
            saved.trim().to_owned()
        } else {
            "C:\\xampp".into()
        };
        Self {
            path,
            apache: false,
            mysql: false,
            simple_mysql: false,
            busy: false,
            lines: vec![],
            rx: None,
            result: None,
            log_path: None,
            _instance: instance,
        }
    }
    fn start(&mut self, ctx: &egui::Context, diagnose_only: bool) {
        let root = PathBuf::from(self.path.trim());
        if let Err(e) = repair::validate_root(&root) {
            self.lines = vec![e];
            self.result = Some(false);
            return;
        }
        let settings = repair::settings_dir();
        let log_path = settings.join(format!(
            "reparo_{}.log",
            Local::now().format("%Y-%m-%d_%H-%M-%S_%f")
        ));
        let mut file = match fs::File::create(&log_path) {
            Ok(f) => f,
            Err(e) => {
                self.lines = vec![format!("Não foi possível criar o registro: {e}")];
                self.result = Some(false);
                return;
            }
        };
        if let Err(e) = fs::write(
            settings.join("xampp-path.txt"),
            root.to_string_lossy().as_bytes(),
        ) {
            self.lines = vec![format!("Não foi possível salvar a configuração: {e}")];
            self.result = Some(false);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        self.lines.clear();
        self.result = None;
        self.log_path = Some(log_path);
        let (apache, mysql) = (self.apache && !diagnose_only, self.mysql && !diagnose_only);
        let simple_mysql = self.simple_mysql;
        let ctx = ctx.clone();
        thread::spawn(move || {
            let mut log = |text: String| {
                let line = format!("[{}] {text}", Local::now().format("%H:%M:%S"));
                if let Err(e) = writeln!(file, "{line}").and_then(|_| file.flush()) {
                    let _ = tx.send(Event::Log(format!("Falha ao atualizar registro: {e}")));
                }
                let _ = tx.send(Event::Log(line));
                ctx.request_repaint();
            };
            log(format!("XAMPP: {}", root.display()));
            let mut ok = true;
            if diagnose_only {
                match repair::mysql_running() {
                    Ok(true) => log("MySQL/MariaDB em execução no Windows. Este diagnóstico é somente de leitura; as mensagens do log podem descrever uma tentativa anterior.".into()),
                    Ok(false) => log("Nenhum processo MySQL/MariaDB detectado no Windows.".into()),
                    Err(e) => log(format!("Não foi possível determinar o estado atual dos processos: {e}")),
                }
                match repair::diagnose_mysql(&root) {
                    Ok(diagnosis) => {
                        log(diagnosis.message().into());
                        if diagnosis.old_tablespaces {
                            log("Aviso adicional: há referências InnoDB a arquivos de tabelas ausentes.".into());
                        }
                        log("Diagnóstico somente de leitura. Se o MySQL estiver ativo, não aplique reparos. O log descreve apenas a última tentativa registrada.".into());
                    }
                    Err(e) => {
                        log(format!("Diagnóstico: {e}"));
                        ok = false;
                    }
                }
            }
            if apache && let Err(e) = repair::repair_apache(&mut log) {
                log(format!("Apache: {e}"));
                ok = false;
            }
            if mysql {
                let result = if simple_mysql {
                    log("Reparo simples: procedimento legado com mysql/backup. Ele pode misturar arquivos InnoDB de origens diferentes e não verifica a integridade do banco.".into());
                    repair::repair_mysql_simple(&root, &mut log, &repair::mysql_stopped)
                } else {
                    repair::repair_mysql(&root, &mut log, &repair::mysql_stopped)
                };
                if let Err(e) = result {
                    log(format!("MySQL: {e}"));
                    ok = false;
                }
            }
            log(if ok {
                "Procedimento concluído. Consulte o diagnóstico e as orientações acima."
            } else {
                "Procedimento encerrado com erro. Consulte os detalhes acima."
            }
            .into());
            let _ = tx.send(Event::Done(ok));
            ctx.request_repaint();
        });
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.rx {
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Log(line) => self.lines.push(line),
                    Event::Done(ok) => {
                        self.busy = false;
                        self.result = Some(ok);
                    }
                }
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        egui::CentralPanel::default().show(ctx,|ui| {
            ui.add_space(8.0);
            ui.heading(concat!("XAMPP Repair v", env!("CARGO_PKG_VERSION")));
            ui.label("Diagnostique o MySQL e recupere falhas Aria com uma cópia completa de segurança.");
            ui.add_space(16.0);
            ui.add_enabled_ui(!self.busy,|ui| {
                ui.label("Pasta de instalação do XAMPP");
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.path).desired_width(470.0));
                    if ui.button("Escolher pasta…").clicked()
                        && let Some(path)=rfd::FileDialog::new().set_title("Selecione a pasta que contém xampp-control.exe").pick_folder() { self.path=path.to_string_lossy().into_owned(); }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| { ui.checkbox(&mut self.apache,"Apache");ui.checkbox(&mut self.mysql,"MySQL");if ui.button("Selecionar ambos").clicked(){self.apache=true;self.mysql=true;} });
                ui.add_space(8.0);
                if self.apache { ui.label("Apache: para o WAS e serviços dependentes (IIS), como net stop was /y."); }
                if self.mysql {
                    ui.label("MySQL: pare o MySQL no XAMPP antes de continuar e mantenha-o parado durante o reparo.");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.simple_mysql, false, "Reparo inteligente (recomendado)");
                        ui.radio_value(&mut self.simple_mysql, true, "Reparo simples (com backup)");
                    });
                    if self.simple_mysql {
                        ui.label("Procedimento antigo: usa mysql/backup, suas pastas de bancos e o ibdata1 original.");
                        ui.colored_label(egui::Color32::from_rgb(235,185,90),"Pode gerar inconsistências InnoDB. Preserva a original; inicie e confira o MySQL manualmente.");
                    } else {
                        ui.label("Diagnostica, recupera Aria em cópia completa e tenta iniciar o MySQL automaticamente.");
                        ui.label("Preserva os arquivos InnoDB. Erros sem tratamento seguro são informados sem reparo automático.");
                    }
                }
                ui.add_space(12.0);
                if ui.button("Diagnosticar MySQL (somente leitura)").clicked() { self.start(ctx, true); }
                if ui.add_enabled(self.apache||self.mysql,egui::Button::new("Reparar selecionados").min_size(egui::vec2(190.0,36.0))).clicked(){self.start(ctx, false);}
            });
            if self.busy { ui.horizontal(|ui|{ui.spinner();ui.label("Trabalhando… aguarde a conclusão antes de iniciar os serviços ou fechar o programa.");}); }
            if let Some(ok)=self.result { ui.colored_label(if ok{egui::Color32::LIGHT_GREEN}else{egui::Color32::LIGHT_RED},if ok{"Concluído. Confira o diagnóstico e as orientações abaixo."}else{"Houve um erro. Veja os detalhes abaixo."}); }
            ui.add_space(12.0); ui.separator();
            ui.horizontal(|ui| {
                ui.label("Detalhes do procedimento");
                if !self.lines.is_empty() && ui.button("Copiar detalhes").clicked() { ctx.copy_text(self.lines.join("\n")); }
                if !self.busy && ui.button("Abrir registros").clicked()
                    && let Err(e)=repair::hidden_command("explorer.exe").arg(repair::settings_dir()).spawn() { self.lines.push(format!("Não foi possível abrir os registros: {e}")); }
            });
            if let Some(path)=&self.log_path { ui.small(format!("Registro: {}",path.display())); }
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui,|ui| { for line in &self.lines { ui.label(line); } });
        });
    }
}
fn main() {
    let result = (|| -> Result<(), String> {
        fs::create_dir_all(repair::settings_dir()).map_err(|e| e.to_string())?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let instance=options.open(repair::settings_dir().join("instance.lock")).map_err(|e|format!("Outra janela do XAMPP Repair pode estar aberta. Feche-a antes de continuar.\n{e}"))?;
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([820.0, 620.0])
                .with_min_inner_size([720.0, 520.0]),
            ..Default::default()
        };
        eframe::run_native(
            "XAMPP Repair",
            options,
            Box::new(move |cc| {
                cc.egui_ctx.set_visuals(egui::Visuals::dark());
                Ok(Box::new(App::new(instance)))
            }),
        )
        .map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        rfd::MessageDialog::new()
            .set_title("XAMPP Repair")
            .set_level(rfd::MessageLevel::Error)
            .set_description(e)
            .show();
    }
}
