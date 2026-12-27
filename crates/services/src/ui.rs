use super::*;
use egui::{Context, TextEdit, Ui};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
};
struct Form {
    schema: Manifest,
    values: BTreeMap<String, String>,
    last: Option<Request>,
    output: Output,
}
struct Job {
    stop: Arc<AtomicBool>,
    rx: Receiver<Result<Output, String>>,
    req: Request,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}

#[derive(Default)]
pub struct Services {
    root: PathBuf,
    forms: Vec<Form>,
    active: usize,
    pending: Option<Request>,
    confirm: String,
    job: Option<Job>,
    error: String,
    profiles: BTreeMap<String, BTreeMap<String, String>>,
    name: String,
    history: VecDeque<(String, BTreeMap<String, String>)>,
}
impl Services {
    pub fn suspend(&mut self) {
        *self = Self::default();
    }
    fn init(&mut self, root: &Path) -> Result<(), String> {
        if self.root != root {
            self.suspend();
            self.root = root.to_owned();
        }
        if self.forms.is_empty() {
            for (raw, _) in GUESTS {
                let schema: Manifest = serde_json::from_str(raw).map_err(stringify)?;
                let values = schema
                    .fields
                    .iter()
                    .map(|f| {
                        (
                            f.key.clone(),
                            f.options.first().unwrap_or(&f.initial).clone(),
                        )
                    })
                    .collect();
                self.forms.push(Form {
                    schema,
                    values,
                    last: None,
                    output: Output::default(),
                })
            }
        }
        Ok(())
    }
    fn dispatch(&mut self, ctx: &Context, req: Request, auth: Authorization) {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = sync_channel(1);
        let flag = stop.clone();
        let task = req.clone();
        let ctx = ctx.clone();
        match std::thread::Builder::new()
            .name("extension-host".into())
            .spawn(move || {
                let _ = tx.send(run(&task, auth, &flag));
                ctx.request_repaint();
            }) {
            Ok(_) => {
                self.job = Some(Job { stop, rx, req });
                self.error.clear();
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.error = "Extension host exited unexpectedly".into()
            }
            Ok(Err(e)) => self.error = e,
            Ok(Ok(output)) => {
                let req = &job.req;
                let f = &mut self.forms[req.plugin];
                f.output = output;
                if req.plugin == 1 {
                    let title = format!(
                        "{} {}",
                        f.schema.actions[req.action - 1],
                        req.get("url").split('?').next().unwrap_or_default()
                    );
                    self.history.push_front((title, req.values.clone()));
                    self.history.truncate(12);
                }
                if req.plugin == 0 {
                    f.last = Some(req.clone());
                }
            }
        }
        self.job = None;
    }

    pub fn show(&mut self, ui: &mut Ui, root: &Path, trusted: bool) -> Option<(PathBuf, usize)> {
        if !trusted {
            self.suspend();
            ui.label("Trust this workspace before using extension services.");
            return None;
        }
        if let Err(e) = self.init(root) {
            ui.label(e);
            return None;
        }
        self.poll();
        let mut open = None;
        let mut trigger = None;
        if let Some(job) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Running extension…");
                if ui.button("Cancel").clicked() {
                    job.stop.store(true, Ordering::Release)
                }
            });
            return None;
        }
        if let Some(req) = &self.pending {
            let write = req.plugin == 0 && req.action == 3;
            let title = &self.forms[req.plugin].schema.actions[req.action - 1];
            ui.strong(format!("Approve {title} · {}", root.display()));
            let mut ok = true;
            match req.plugin {
                0 => {
                    if req.get("driver") == "PostgreSQL" {
                        ui.label(format!(
                            "{}@{}:{}/{}",
                            req.get("user"),
                            req.get("host"),
                            req.get("port"),
                            req.get("database")
                        ));
                    } else {
                        ui.label(req.get("path"));
                    }
                    if write {
                        ui.label("This may permanently change data. Type WRITE to commit.");
                        ui.text_edit_singleline(&mut self.confirm);
                    }
                }
                1 => {
                    ui.label("Send this request to the displayed endpoint. No redirects.");
                }
                _ => {
                    ui.label("Discovery and test execution can run arbitrary project code.");
                }
            }
            let mut proceed = false;
            let mut back = false;
            let mut view = Vec::new();
            for key in match req.plugin {
                0 if req.action != 1 => vec!["sql"],
                1 => vec!["url", "headers", "body"],
                2 => vec!["driver", "directory", "test"],
                _ => Vec::new(),
            } {
                let value = if req.plugin == 1 {
                    host::expand(req, key).unwrap_or_else(|e| {
                        ok = false;
                        e
                    })
                } else {
                    req.get(key).into()
                };
                view.push(format!("{key} · {value}"))
            }
            ui.horizontal(|ui| {
                proceed = ui
                    .add_enabled(
                        ok && (!write || self.confirm == "WRITE"),
                        egui::Button::new("Approve"),
                    )
                    .clicked();
                back = ui.button("Cancel").clicked();
            });
            egui::ScrollArea::vertical().show(ui, |ui| {
                for s in view {
                    ui.monospace(s);
                }
            });
            if proceed {
                let req = self.pending.take().unwrap();
                self.dispatch(
                    ui.ctx(),
                    req,
                    Authorization {
                        trusted,
                        confirmed: true,
                        write,
                    },
                );
            } else if back {
                self.pending = None
            }
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            for (i, f) in self.forms.iter().enumerate() {
                ui.selectable_value(&mut self.active, i, &f.schema.title);
            }
        });
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        let plugin = self.active;
        let f = &mut self.forms[plugin];
        egui::ScrollArea::both().id_salt(("services",plugin)).show(ui,|ui|{
            if plugin==0 {
                ui.horizontal_wrapped(|ui|{
                    ui.add(TextEdit::singleline(&mut self.name).desired_width(140.).hint_text("Connection name"));
                    if ui.add_enabled(!self.name.trim().is_empty(),egui::Button::new("Save for session")).clicked(){
                        let mut profile=f.values.clone();profile.insert("sql".into(),String::new());self.profiles.insert(self.name.clone(),profile);
                    }
                    if !self.profiles.is_empty(){
                        ui.menu_button("Connections",|ui|{
                            for (name,profile) in &self.profiles{if ui.button(name).clicked(){f.values=profile.clone();self.name=name.clone();ui.close();}}
                        });
                        if ui.add_enabled(self.profiles.contains_key(&self.name),egui::Button::new("Forget")).clicked(){self.profiles.remove(&self.name);}
                    }
                });
                if f.values.get("driver").is_some_and(|s|s=="PostgreSQL"){ui.weak("Requires psql configured for noninteractive login. Remote hosts require verified TLS.");}
            }
            if plugin==1{
                ui.weak("Requires curl. Request history stays in memory for this workspace session.");
                if !self.history.is_empty(){ui.menu_button("History",|ui|{
                    for (title,values) in &self.history{if ui.button(title).clicked(){f.values=values.clone();ui.close();}}
                    if ui.button("Clear history").clicked(){self.history.clear();ui.close();}
                });}
            }
            for field in &f.schema.fields{
                if !field.when.is_empty() && f.values.get("driver")!=Some(&field.when){continue}
                let value=f.values.entry(field.key.clone()).or_default();
                ui.label(&field.label);
                if !field.options.is_empty(){egui::ComboBox::from_id_salt((plugin,&field.key)).selected_text(value.as_str()).show_ui(ui,|ui|{
                    for option in &field.options{ui.selectable_value(value,option.clone(),option);}
                });}else if field.rows>1{
                    ui.add(TextEdit::multiline(value).code_editor().desired_rows(field.rows).desired_width(420.));
                }else{ui.add(TextEdit::singleline(value).desired_width(400.));}
            }
            ui.horizontal_wrapped(|ui|{
                for (i,action) in f.schema.actions.iter().enumerate(){
                    if ui.button(action).clicked(){trigger=Some(Request{plugin,action:i+1,values:f.values.clone(),root:root.to_owned(),page:0});}
                }
            });
            if let Some(last)=&f.last && last.values==f.values && (last.page>0||f.output.more){
                ui.horizontal(|ui|{
                    if ui.add_enabled(last.page>0,egui::Button::new("Previous page")).clicked(){trigger=Some(Request{page:last.page-1,..last.clone()});}
                    if ui.add_enabled(f.output.more,egui::Button::new("Next page")).clicked(){trigger=Some(Request{page:last.page+1,..last.clone()});}
                });
            }
            ui.separator();
            for name in &f.output.tests{
                if ui.link(name).clicked(){f.values.insert("test".into(),name.clone());}
            }
            for (path,line) in &f.output.links{
                if ui.link(format!("{} · {}",path.display(),line+1)).clicked(){open=Some((path.clone(),*line))}
            }
            if !f.output.columns.is_empty(){
                egui::Grid::new("database-table").striped(true).show(ui,|ui|{
                    for col in &f.output.columns{ui.strong(col);}
                    ui.end_row();
                    for row in &f.output.rows{for cell in row{ui.monospace(cell);}ui.end_row();}
                });
            }
            if !f.output.text.is_empty(){ui.monospace(&f.output.text);}
        });
        if trigger.is_some() {
            self.confirm.clear();
            self.pending = trigger;
        }
        open
    }
}
