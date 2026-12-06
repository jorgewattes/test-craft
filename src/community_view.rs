use crate::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

fn select_group(
    entries: &[&community::Entry],
    checked: &mut BTreeSet<u64>,
    present: &BTreeSet<u64>,
    selected: bool,
) {
    for entry in entries {
        let id = entry.question.id;
        if selected && !present.contains(&id) {
            checked.insert(id);
        } else {
            checked.remove(&id);
        }
    }
}

fn group_checkbox(
    ui: &mut egui::Ui,
    label: &str,
    entries: &[&community::Entry],
    checked: &mut BTreeSet<u64>,
    present: &BTreeSet<u64>,
) {
    let available = entries
        .iter()
        .filter(|e| !present.contains(&e.question.id))
        .count();
    let selected = entries
        .iter()
        .filter(|e| !present.contains(&e.question.id) && checked.contains(&e.question.id))
        .count();
    let mut all = available > 0 && selected == available;
    ui.horizontal_wrapped(|ui| {
        let response = ui.add_enabled(
            available > 0,
            egui::Checkbox::new(&mut all, format!("{label} ({})", entries.len()))
                .indeterminate(selected > 0 && selected < available),
        );
        if response.changed() {
            select_group(entries, checked, present, all);
        }
        let files: BTreeSet<_> = entries.iter().map(|e| e.file.as_str()).collect();
        response.on_hover_text(format!(
            "Arquivos: {}",
            files.into_iter().collect::<Vec<_>>().join(", ")
        ));
        if available == 0 {
            small(ui, "Todas já no banco");
        } else {
            small(ui, format!("{available} novas · {selected} selecionadas"));
        }
        let errors = entries
            .iter()
            .filter(|e| !present.contains(&e.question.id) && e.validation_error.is_some())
            .count();
        if errors > 0 {
            ui.colored_label(ERROR, format!("{errors} para revisar"));
        }
    });
}

pub struct Browser {
    pub open: bool,
    catalog: Option<community::Catalog>,
    checked: BTreeSet<u64>,
    present: BTreeSet<u64>,
    search: String,
    repository: String,
    note: String,
    error: bool,
    loading: Option<mpsc::Receiver<Result<community::Catalog, String>>>,
    cancelled: Arc<AtomicBool>,
}
impl Default for Browser {
    fn default() -> Self {
        Self {
            open: false,
            catalog: None,
            checked: BTreeSet::new(),
            present: BTreeSet::new(),
            search: String::new(),
            repository: updater::Settings::default().repository,
            note: String::new(),
            error: false,
            loading: None,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
impl Browser {
    fn set_catalog(&mut self, catalog: community::Catalog, bank: &Bank) {
        let keys: BTreeSet<_> = bank.questions.iter().map(community::question_key).collect();
        self.present = catalog
            .entries
            .iter()
            .filter(|e| keys.contains(&community::question_key(&e.question)))
            .map(|e| e.question.id)
            .collect();
        self.catalog = Some(catalog);
        self.checked.clear();
        self.error = false;
    }
    pub fn open(&mut self, ctx: &egui::Context, bank: &Bank) {
        self.open = true;
        if self.catalog.is_some() {
            let keys: BTreeSet<_> = bank.questions.iter().map(community::question_key).collect();
            self.present = self
                .catalog
                .as_ref()
                .unwrap()
                .entries
                .iter()
                .filter(|e| keys.contains(&community::question_key(&e.question)))
                .map(|e| e.question.id)
                .collect();
            self.checked.retain(|id| !self.present.contains(id));
        }
        self.refresh(ctx, None, false);
    }
    fn stop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.loading = None;
    }
    fn refresh(&mut self, ctx: &egui::Context, folder: Option<PathBuf>, bundled: bool) {
        self.stop();
        let (tx, rx) = mpsc::channel();
        self.cancelled = Arc::new(AtomicBool::new(false));
        let cancelled = self.cancelled.clone();
        let repo = self.repository.clone();
        let fallback = self.catalog.is_none();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match folder {
                Some(folder) => community::local(&folder),
                None if bundled => community::bundled(),
                None => community::remote(&repo, cancelled).or_else(|e| {
                    if fallback {
                        community::bundled()
                    } else {
                        Err(e)
                    }
                }),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.loading = Some(rx);
        self.note = "Carregando catálogo…".into();
        self.error = false;
    }
    pub fn show(&mut self, ctx: &egui::Context, bank: &Bank) -> Option<Bank> {
        if !self.open {
            return None;
        }
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(result) => {
                    self.loading = None;
                    match result {
                        Ok(c) => {
                            self.set_catalog(c, bank);
                            self.note =
                                "Catálogo carregado. Selecione os assuntos ou subtópicos desejados.".into();
                        }
                        Err(e) => {
                            self.note = format!("{e} O catálogo anterior continua disponível.");
                            self.error = true;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.note = "Consulta interrompida. Tente novamente.".into();
                    self.error = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        let mut close = false;
        let mut import = false;
        egui::Modal::new(egui::Id::new("community_browser")).show(ctx, |ui| {
            let screen = ctx.screen_rect();
            ui.set_width((screen.width() - 48.).clamp(280., 960.));
            ui.set_height((screen.height() - 64.).clamp(320., 780.));
            ui.heading("Banco comunitário de questões");
            small(ui, "Marque assuntos ou subtópicos para importar todas as suas questões. A quantidade aparece entre parênteses.");
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if let Some(catalog) = &self.catalog { small(ui, &catalog.source); }
                if ui.add_enabled(self.loading.is_none(), egui::Button::new("Atualizar catálogo")).clicked() {
                    self.refresh(ctx, None, false);
                }
                if self.loading.is_some() {
                    ui.spinner();
                    if ui.button("Cancelar").clicked() {
                        self.stop(); self.note = "Consulta cancelada. Catálogo anterior mantido.".into(); self.error = false;
                    }
                }
            });
            egui::CollapsingHeader::new("Fontes e configurações").show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("community_settings").max_height(115.).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Repositório:");
                        ui.add_enabled(self.loading.is_none(), egui::TextEdit::singleline(&mut self.repository).desired_width(230.));
                        if ui.add_enabled(self.loading.is_none(), egui::Button::new("Aplicar e atualizar")).clicked() { self.refresh(ctx, None, false); }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Abrir pasta de questões…").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().set_title("Escolha a pasta questoes que contém index.json").pick_folder() { self.refresh(ctx, Some(folder), false); }
                        }
                        if ui.button("Usar cópia incluída").clicked() {
                            self.refresh(ctx, None, true);
                        }
                        if let Ok(repo) = updater::repository(&self.repository) {
                            ui.hyperlink_to("Ver banco e contribuir", format!("https://github.com/{repo}/tree/main/questoes"));
                        }
                    });
                });
            });
            if self.error {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ERROR, "Não foi possível atualizar. Você pode usar o catálogo disponível.");
                    ui.label("Detalhes").on_hover_text(&self.note);
                });
            } else if !self.note.is_empty() && self.loading.is_some() { small(ui, &self.note); }
            rule(ui);
            if let Some(catalog) = &self.catalog {
                    let mut groups: BTreeMap<String, Vec<&community::Entry>> = BTreeMap::new();
                    for entry in &catalog.entries {
                        groups.entry(entry.question.category.clone()).or_default().push(entry);
                    }
                    let subjects: BTreeSet<_> = groups.keys().map(|path| path.split('/').next().unwrap().to_owned()).collect();
                    ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Buscar assunto ou subtópico…").desired_width(f32::INFINITY));
                    let visible: Vec<_> = groups.iter().filter(|(path, _)| bank_view::category_search_matches(path, &self.search)).collect();
                    ui.horizontal_wrapped(|ui| {
                        small(ui, format!("{} subtópicos encontrados · {} questões selecionadas · {} já no banco", visible.len(), self.checked.len(), self.present.len()));
                        if ui.button("Selecionar tópicos encontrados").clicked() {
                            for (_, entries) in &visible {
                                select_group(entries, &mut self.checked, &self.present, true);
                            }
                        }
                        if ui.button("Limpar seleção").clicked() { self.checked.clear(); }
                    });
                    small(ui, "Marcar um assunto inclui todos os seus subtópicos. Questões já no banco não serão importadas novamente.");
                    ui.add_space(6.);
                    egui::ScrollArea::vertical().id_salt("community_topics").max_height((ui.available_height() - 100.).max(60.)).auto_shrink([false, false]).show(ui, |ui| {
                        if visible.is_empty() { ui.label("Nenhum assunto ou subtópico encontrado. Tente outro termo de busca."); }
                        for subject in subjects {
                            let topics: Vec<_> = visible.iter().filter(|(path, _)| path.split('/').next() == Some(subject.as_str())).collect();
                            if topics.is_empty() { continue; }
                            let entries: Vec<_> = catalog.entries.iter().filter(|e| e.question.category.split('/').next() == Some(subject.as_str())).collect();
                            ui.push_id(&subject, |ui| {
                                card().show(ui, |ui| {
                                    group_checkbox(ui, &subject, &entries, &mut self.checked, &self.present);
                                    ui.indent("subtopics", |ui| {
                                        for (path, entries) in topics {
                                            let label = path.split_once('/').map_or(path.as_str(), |(_, topic)| topic).replace('/', " / ");
                                            ui.push_id(path, |ui| {
                                                group_checkbox(ui, &label, entries, &mut self.checked, &self.present);
                                            });
                                        }
                                    });
                                });
                                ui.add_space(5.);
                            });
                        }
                    });
            } else {
                ui.allocate_space(egui::vec2(ui.available_width(), (ui.available_height() - 100.).max(60.)));
            }
                rule(ui);
                small(ui, "Os grupos selecionados são mantidos durante a busca. Confira as categorias na próxima etapa para salvar.");
                ui.horizontal_wrapped(|ui| {
                    import = ui.add_enabled(!self.checked.is_empty() && self.loading.is_none(), egui::Button::new(R::new(format!("Conferir {} questões selecionadas", self.checked.len())).color(C::WHITE)).fill(TEAL)).clicked();
                    close = secondary(ui, "Fechar").clicked();
                });
        });
        if import {
            if let Some(catalog) = &self.catalog {
                match community::selected(catalog, &self.checked, bank) {
                    Ok(bank) => {
                        self.open = false;
                        self.stop();
                        return Some(bank);
                    }
                    Err(e) => {
                        self.note = e;
                        self.error = true;
                    }
                }
            }
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
            self.stop();
        }
        None
    }
}
impl App {
    pub(crate) fn community_dialog(&mut self, ctx: &egui::Context) {
        if let Some(bank) = self.community.show(ctx, &self.bank) {
            let (tx, rx) = std::sync::mpsc::channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let destinations = bank
                    .questions
                    .iter()
                    .map(|q| (q.category.clone(), q.category.clone()))
                    .collect();
                let errors = bank
                    .questions
                    .iter()
                    .filter_map(|q| validate(q).err().map(|e| (q.id, e)))
                    .collect();
                let _ = tx.send(Ok(ImportReview {
                    bank,
                    errors,
                    source: "Seleção do banco comunitário".into(),
                    destinations,
                    overrides: BTreeMap::new(),
                }));
                ctx.request_repaint();
            });
            self.import_errors = false;
            self.import_loading = Some(rx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_selection_includes_whole_topics_and_skips_existing_copies() {
        let catalog = community::bundled().unwrap();
        let category = &catalog.entries[0].question.category;
        let subject = category.split('/').next().unwrap();
        let topic: Vec<_> = catalog
            .entries
            .iter()
            .filter(|e| &e.question.category == category)
            .collect();
        let whole_subject: Vec<_> = catalog
            .entries
            .iter()
            .filter(|e| e.question.category.split('/').next() == Some(subject))
            .collect();
        assert!(topic.len() > 1);
        assert!(whole_subject.len() > topic.len());
        let present = BTreeSet::from([topic[0].question.id]);
        let mut checked = BTreeSet::new();
        select_group(&topic, &mut checked, &present, true);
        assert_eq!(checked.len(), topic.len() - 1);
        select_group(&whole_subject, &mut checked, &present, true);
        assert_eq!(checked.len(), whole_subject.len() - 1);
        select_group(&topic, &mut checked, &present, false);
        assert_eq!(checked.len(), whole_subject.len() - topic.len());
        assert!(topic.iter().all(|e| !checked.contains(&e.question.id)));
        select_group(&whole_subject, &mut checked, &present, true);
        let bank = Bank {
            version: 1,
            questions: vec![topic[0].question.clone()],
            category_labels: vec![],
        };
        let imported = community::selected(&catalog, &checked, &bank).unwrap();
        assert_eq!(imported.questions.len(), whole_subject.len() - 1);
        assert!(imported
            .questions
            .iter()
            .all(|q| q.category.split('/').next() == Some(subject)));
        select_group(&whole_subject, &mut checked, &present, false);
        assert!(checked.is_empty());
    }

    #[test]
    fn modal_browses_filters_keeps_selection_and_closes_without_changing_bank() {
        let bank = Bank {
            version: 1,
            questions: vec![],
            category_labels: vec![],
        };
        let mut browser = Browser::default();
        browser.set_catalog(community::bundled().unwrap(), &bank);
        browser.open = true;
        browser.checked.extend([1, 3]);
        browser.search = "Eletricidade CC".into();
        browser.error = true;
        browser.note = "Falha ao consultar o repositório. ".repeat(20);
        let ctx = egui::Context::default();
        for (width, height) in [(740., 560.), (900., 640.), (1280., 800.)] {
            let mut shapes = Vec::new();
            for _ in 0..3 {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, height),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        assert!(browser.show(ctx, &bank).is_none());
                    },
                );
                assert!(!output.shapes.is_empty());
                assert_eq!(browser.checked.len(), 2);
                shapes = output.shapes;
            }
            for label in [
                "Conferir 2 questões selecionadas",
                "Fechar",
                "Eletricidade CC (56)",
            ] {
                let (clip, text) = shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                            Some((shape.clip_rect, text))
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing visible control: {label}"));
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                assert!(
                    clip.contains_rect(rect),
                    "{label} is clipped at {width} × {height}: {rect:?} / {clip:?}"
                );
                assert!(
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))
                        .contains_rect(rect),
                    "{label} is outside the window"
                );
            }
        }
        let _ = ctx.run(
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                assert!(browser.show(ctx, &bank).is_none());
            },
        );
        assert!(!browser.open);
        assert!(bank.questions.is_empty());
    }
}
