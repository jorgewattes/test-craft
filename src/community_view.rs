use crate::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};

pub struct Browser {
    pub open: bool,
    catalog: Option<community::Catalog>,
    checked: BTreeSet<u64>,
    present: BTreeSet<u64>,
    subject: String,
    subtopic: String,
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
            subject: String::new(),
            subtopic: String::new(),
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
        self.subject.clear();
        self.subtopic.clear();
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
                                "Catálogo carregado. Selecione as questões desejadas.".into();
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
            small(ui, "Escolha as questões para adicionar ao seu banco. Confira os detalhes antes de importar.");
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
                    let subjects: BTreeSet<_> = catalog.entries.iter().map(|e| e.question.category.split('/').next().unwrap().to_owned()).collect();
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Assunto");
                        egui::ComboBox::from_id_salt("community_subject").selected_text(if self.subject.is_empty() { "Todos os assuntos" } else { &self.subject })
                            .show_ui(ui, |ui| {
                                let old = self.subject.clone();
                                ui.selectable_value(&mut self.subject, String::new(), "Todos os assuntos");
                                for subject in subjects { ui.selectable_value(&mut self.subject, subject.clone(), &subject); }
                                if old != self.subject { self.subtopic.clear(); }
                            });
                        ui.label("Subtópico");
                        let paths: BTreeSet<_> = catalog.entries.iter().filter(|e| self.subject.is_empty() || e.question.category.split('/').next() == Some(self.subject.as_str()))
                            .map(|e| e.question.category.clone()).collect();
                        egui::ComboBox::from_id_salt("community_subtopic").selected_text(if self.subtopic.is_empty() { "Todos os subtópicos" } else { self.subtopic.split_once('/').map_or(self.subtopic.as_str(), |(_, sub)| sub) })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.subtopic, String::new(), "Todos os subtópicos");
                                for path in paths { ui.selectable_value(&mut self.subtopic, path.clone(), path.replace('/', " / ")); }
                            });
                    });
                    ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Buscar título, assunto ou enunciado…").desired_width(f32::INFINITY));
                    let visible: Vec<_> = catalog.entries.iter().filter(|e| {
                        (self.subject.is_empty() || e.question.category.split('/').next() == Some(self.subject.as_str()))
                        && (self.subtopic.is_empty() || e.question.category == self.subtopic)
                        && bank_view::category_search_matches(&format!("{} {} {}", e.question.title, e.question.category, e.question.text), &self.search)
                    }).collect();
                    ui.horizontal_wrapped(|ui| {
                        small(ui, format!("{} encontradas · {} selecionadas · {} já no banco", visible.len(), self.checked.len(), self.present.len()));
                        if ui.button("Selecionar resultados").clicked() {
                            self.checked.extend(visible.iter().filter(|e| !self.present.contains(&e.question.id)).map(|e| e.question.id));
                        }
                        if ui.button("Limpar seleção").clicked() { self.checked.clear(); }
                    });
                    ui.add_space(6.);
                    egui::ScrollArea::vertical().id_salt("community_questions").max_height((ui.available_height() - 100.).max(60.)).auto_shrink([false, false]).show(ui, |ui| {
                        if visible.is_empty() { ui.label("Nenhuma questão encontrada. Tente outro assunto ou termo de busca."); }
                        for entry in visible {
                            let q = &entry.question;
                            let present = self.present.contains(&q.id);
                            ui.push_id(q.id, |ui| {
                                card().show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        let mut checked = self.checked.contains(&q.id);
                                        if ui.add_enabled(!present, egui::Checkbox::new(&mut checked, R::new(&q.title).strong())).changed() {
                                            if checked { self.checked.insert(q.id); } else { self.checked.remove(&q.id); }
                                        }
                                        if present { ui.colored_label(TEAL, "Já no banco"); }
                                        if let Some(error) = &entry.validation_error {
                                            ui.colored_label(ERROR, "Revisar alternativas / valores").on_hover_text(error);
                                        }
                                        if let Some(level) = q.difficulty { small(ui, level.label()); }
                                    });
                                    small(ui, q.category.replace('/', " / "));
                                    egui::CollapsingHeader::new("Ver questão").show(ui, |ui| {
                                        match display_preview(q, 1) {
                                            Ok(instance) => {
                                                ui.label(&instance.text);
                                                show_pictures(ui, &instance.pictures);
                                                for (i, a) in instance.answers.iter().enumerate() {
                                                    ui.label(format!("{}) {}{}", answer_label(i), a.text, if a.correct { " ✓" } else { "" }));
                                                    show_pictures(ui, &a.pictures);
                                                }
                                                if !instance.values.is_empty() { small(ui, "Exemplo calculado; novas versões sorteiam outros valores."); }
                                            }
                                            Err(e) => { ui.colored_label(ERROR, e); }
                                        }
                                        small(ui, format!("Arquivo: {}", entry.file));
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
                small(ui, "A seleção é mantida entre filtros. Confira as categorias na próxima etapa para salvar.");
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
        browser.subject = "Eletricidade CC".into();
        browser.search = String::new();
        browser.error = true;
        browser.note = "Falha ao consultar o repositório. ".repeat(20);
        let first_title = browser.catalog.as_ref().unwrap().entries[0]
            .question
            .title
            .clone();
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
                first_title.as_str(),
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
