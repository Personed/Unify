mod backend;

use backend::{
    appimage_install_args, catalog_args, cli_path, pacman_update_system_args, parse_catalog,
    parse_installed, parse_operation_view, parse_operations, parse_plan, plan_args_for_installed,
    plan_args_for_package, run_cli, terminal_status, InstalledRow, OperationRequest, OperationRow,
    PackageRow, PlanData,
};
use gtk4::accessible::{Property, Relation};
use gtk4::glib::{self, ControlFlow};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const PROVIDERS: &[(&str, &str)] = &[
    ("pacman", "Pacman system"),
    ("apt", "APT system"),
    ("dnf", "DNF system"),
    ("zypper", "Zypper system"),
    ("snap", "Snap system"),
    ("flatpak", "Flatpak"),
];

#[derive(Default)]
struct GuiState {
    catalog_rows: Vec<PackageRow>,
    installed_rows: Vec<InstalledRow>,
    history_rows: Vec<OperationRow>,
    busy: bool,
    active_operation: Option<String>,
}

enum UiEvent {
    SearchDone(Result<Vec<PackageRow>, String>),
    ScanDone {
        rows: Result<Vec<InstalledRow>, String>,
        scan_warning: Option<String>,
    },
    HistoryDone(Result<Vec<OperationRow>, String>),
    PlanDone {
        description: String,
        result: Result<PlanData, String>,
    },
    SubmitStarted(Result<String, String>),
    OperationProgress(OperationRow),
    OperationTerminal(OperationRow),
    CancelDone(Result<String, String>),
}

#[derive(Clone)]
struct Ui {
    window: adw::ApplicationWindow,
    spinner: gtk4::Spinner,
    status: gtk4::Label,
    stack: gtk4::Stack,
    provider_combo: gtk4::DropDown,
    scope_combo: gtk4::DropDown,
    remote_entry: gtk4::Entry,
    search_entry: gtk4::SearchEntry,
    catalog_list: gtk4::ListBox,
    catalog_details: gtk4::Label,
    install_button: gtk4::Button,
    update_button: gtk4::Button,
    remove_button: gtk4::Button,
    base_button: gtk4::Button,
    installed_list: gtk4::ListBox,
    installed_details: gtk4::Label,
    installed_update: gtk4::Button,
    installed_remove: gtk4::Button,
    appimage_entry: gtk4::Entry,
    appimage_import: gtk4::Button,
    history_list: gtk4::ListBox,
    history_details: gtk4::Label,
    cancel_button: gtk4::Button,
    state: Rc<RefCell<GuiState>>,
    cli: Rc<PathBuf>,
    tx: mpsc::Sender<UiEvent>,
}

fn main() {
    let application = adw::Application::builder()
        .application_id("dev.unify.Unify")
        .build();
    application.connect_activate(build_ui);
    application.run();
}

fn label(text: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_selectable(true);
    label
}

fn section_label(text: &str) -> gtk4::Label {
    let label = label(text);
    label.add_css_class("heading");
    label
}

fn catalog_selector(row: &gtk4::Box, name: &str, items: &[&str]) -> gtk4::DropDown {
    let caption = gtk4::Label::new(Some(name));
    caption.set_xalign(0.0);
    let dropdown = gtk4::DropDown::from_strings(items);
    dropdown.set_selected(0);
    dropdown.update_relation(&[Relation::LabelledBy(&[caption.upcast_ref()])]);

    let field = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    field.append(&caption);
    field.append(&dropdown);
    row.append(&field);
    dropdown
}

fn scrolled(child: &impl IsA<gtk4::Widget>) -> gtk4::ScrolledWindow {
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_child(Some(child));
    scroll.set_vexpand(true);
    scroll.set_hexpand(true);
    scroll
}

fn build_ui(app: &adw::Application) {
    let (tx, rx) = mpsc::channel();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Unify")
        .default_width(950)
        .default_height(700)
        .build();
    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    root.append(&adw::HeaderBar::new());

    let main = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    main.set_vexpand(true);
    let sidebar = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    sidebar.set_margin_start(12);
    sidebar.set_margin_end(12);
    sidebar.set_margin_top(12);
    sidebar.set_margin_bottom(12);
    sidebar.set_size_request(170, -1);
    let stack = gtk4::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    let catalog_page = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    catalog_page.set_margin_start(14);
    catalog_page.set_margin_end(14);
    catalog_page.set_margin_top(14);
    catalog_page.set_margin_bottom(14);
    let installed_page = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    installed_page.set_margin_start(14);
    installed_page.set_margin_end(14);
    installed_page.set_margin_top(14);
    installed_page.set_margin_bottom(14);
    let history_page = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    history_page.set_margin_start(14);
    history_page.set_margin_end(14);
    history_page.set_margin_top(14);
    history_page.set_margin_bottom(14);

    stack.add_titled(&catalog_page, Some("catalog"), "Catálogo");
    stack.add_titled(&installed_page, Some("installed"), "Instalado");
    stack.add_titled(&history_page, Some("history"), "Histórico");

    for (id, title) in [
        ("catalog", "Catálogo"),
        ("installed", "Instalado"),
        ("history", "Histórico"),
    ] {
        let button = gtk4::Button::with_label(title);
        let stack = stack.clone();
        let id = id.to_string();
        button.connect_clicked(move |_| stack.set_visible_child_name(&id));
        sidebar.append(&button);
    }
    let spinner = gtk4::Spinner::new();
    spinner.set_margin_top(12);
    sidebar.append(&spinner);
    main.append(&sidebar);
    main.append(&gtk4::Separator::new(gtk4::Orientation::Vertical));
    main.append(&stack);
    root.append(&main);

    let status = label(
        "Pronto. Nenhuma operação foi simulada; resultados aparecem após o backend real responder.",
    );
    status.set_margin_start(10);
    status.set_margin_end(10);
    status.set_margin_bottom(8);
    root.append(&status);
    window.set_content(Some(&root));

    // Catálogo.
    catalog_page.append(&section_label("Catálogo e operações planejadas"));
    let controls = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let provider_names: Vec<_> = PROVIDERS.iter().map(|(_, title)| *title).collect();
    let provider_combo = catalog_selector(&controls, "Provedor do catálogo", &provider_names);
    let scope_combo = catalog_selector(&controls, "Escopo da instalação", &["Usuário", "Sistema"]);
    let remote_entry = gtk4::Entry::new();
    remote_entry.set_valign(gtk4::Align::End);
    remote_entry.set_text("flathub");
    remote_entry.set_placeholder_text(Some("repositório Flatpak"));
    remote_entry.update_property(&[Property::Label("Repositório Flatpak")]);
    controls.append(&remote_entry);
    let search_entry = gtk4::SearchEntry::new();
    search_entry.set_valign(gtk4::Align::End);
    search_entry.set_placeholder_text(Some("termo de busca"));
    search_entry.update_property(&[Property::Label("Buscar no catálogo")]);
    search_entry.set_hexpand(true);
    controls.append(&search_entry);
    let search_button = gtk4::Button::with_label("Buscar");
    search_button.set_valign(gtk4::Align::End);
    controls.append(&search_button);
    catalog_page.append(&controls);

    let catalog_lists = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let catalog_list = gtk4::ListBox::new();
    catalog_list.set_selection_mode(gtk4::SelectionMode::Single);
    catalog_lists.append(&scrolled(&catalog_list));
    let catalog_details = label("Busque um pacote para ver origem, escopo e capacidades reais.");
    catalog_details.set_width_chars(42);
    catalog_lists.append(&scrolled(&catalog_details));
    catalog_page.append(&catalog_lists);

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let install_button = gtk4::Button::with_label("Planejar instalação");
    let update_button = gtk4::Button::with_label("Planejar atualização");
    let remove_button = gtk4::Button::with_label("Planejar remoção");
    let base_button = gtk4::Button::with_label("Planejar atualização da base Pacman");
    actions.append(&install_button);
    actions.append(&update_button);
    actions.append(&remove_button);
    actions.append(&base_button);
    catalog_page.append(&actions);
    catalog_page.append(&label("Somente ações implementadas pelo backend são enviadas. Erros de provider, autenticação, lock ou capacidade aparecem aqui sem fingir sucesso."));

    // Instalado.
    installed_page.append(&section_label("Aplicativos e instalações observadas"));
    let scan_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let scan_button = gtk4::Button::with_label("Atualizar inventário sem elevação");
    scan_row.append(&scan_button);
    installed_page.append(&scan_row);
    let installed_lists = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let installed_list = gtk4::ListBox::new();
    installed_lists.append(&scrolled(&installed_list));
    let installed_details =
        label("O inventário é reconciliado pelo scanner sem executar comandos de aplicativos.");
    installed_details.set_width_chars(44);
    installed_lists.append(&scrolled(&installed_details));
    installed_page.append(&installed_lists);
    let installed_actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let installed_update = gtk4::Button::with_label("Planejar atualização");
    let installed_remove = gtk4::Button::with_label("Planejar remoção");
    installed_actions.append(&installed_update);
    installed_actions.append(&installed_remove);
    installed_page.append(&installed_actions);
    installed_page.append(&section_label("Importar AppImage local"));
    let appimage_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let appimage_entry = gtk4::Entry::new();
    appimage_entry.set_placeholder_text(Some("/caminho/absoluto/App.AppImage"));
    appimage_entry.update_property(&[Property::Label("Caminho do AppImage")]);
    appimage_entry.set_hexpand(true);
    let appimage_import = gtk4::Button::with_label("Planejar importação");
    appimage_row.append(&appimage_entry);
    appimage_row.append(&appimage_import);
    installed_page.append(&appimage_row);
    installed_page.append(&label("AppImages não são executadas. A atualização digest-fixada permanece disponível pela CLI quando exige novo artifact/URL; a GUI deixa isso explícito em vez de simular escolha automática."));

    // Histórico.
    history_page.append(&section_label("Histórico durável e reconexão"));
    let history_controls = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let refresh_history_button_widget = gtk4::Button::with_label("Recarregar histórico");
    let cancel_button = gtk4::Button::with_label("Solicitar cancelamento limitado");
    history_controls.append(&refresh_history_button_widget);
    history_controls.append(&cancel_button);
    history_page.append(&history_controls);
    let history_lists = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let history_list = gtk4::ListBox::new();
    history_lists.append(&scrolled(&history_list));
    let history_details =
        label("Operações ficam no journal do serviço e podem ser reconectadas após fechar a GUI.");
    history_details.set_width_chars(44);
    history_lists.append(&scrolled(&history_details));
    history_page.append(&history_lists);
    history_page.append(&label("Cancelamento é limitado às fases suportadas; uma transação nativa iniciada não é morta pela GUI."));

    let ui = Ui {
        window: window.clone(),
        spinner,
        status,
        stack,
        provider_combo,
        scope_combo,
        remote_entry,
        search_entry,
        catalog_list,
        catalog_details,
        install_button,
        update_button,
        remove_button,
        base_button,
        installed_list,
        installed_details,
        installed_update,
        installed_remove,
        appimage_entry,
        appimage_import,
        history_list,
        history_details,
        cancel_button,
        state: Rc::new(RefCell::new(GuiState::default())),
        cli: Rc::new(cli_path()),
        tx,
    };

    wire_ui(
        &ui,
        search_button,
        scan_button,
        refresh_history_button_widget,
    );
    handle_events(ui.clone(), rx);
    refresh_inventory(ui.clone());
    refresh_history(ui.clone());
    ui.search_entry.grab_focus();
    ui.window.present();
}

fn wire_ui(
    ui: &Ui,
    search_button: gtk4::Button,
    scan_button: gtk4::Button,
    refresh_history_button: gtk4::Button,
) {
    search_button.connect_clicked({
        let ui = ui.clone();
        move |_| start_search(ui.clone())
    });
    ui.search_entry.connect_activate({
        let ui = ui.clone();
        move |_| start_search(ui.clone())
    });
    ui.catalog_list.connect_row_selected({
        let ui = ui.clone();
        move |_, row| {
            if let Some(row) = row {
                show_catalog_row(ui.clone(), row.index() as usize);
            }
        }
    });
    for (button, request) in [
        (&ui.install_button, OperationRequest::Install),
        (&ui.update_button, OperationRequest::Update),
        (&ui.remove_button, OperationRequest::Remove),
    ] {
        button.connect_clicked({
            let ui = ui.clone();
            move |_| plan_selected_catalog(ui.clone(), request.clone())
        });
    }
    ui.base_button.connect_clicked({
        let ui = ui.clone();
        move |_| plan_pacman_update_system(ui.clone())
    });
    scan_button.connect_clicked({
        let ui = ui.clone();
        move |_| refresh_inventory(ui.clone())
    });
    ui.installed_list.connect_row_selected({
        let ui = ui.clone();
        move |_, row| {
            if let Some(row) = row {
                show_installed_row(ui.clone(), row.index() as usize);
            }
        }
    });
    ui.installed_update.connect_clicked({
        let ui = ui.clone();
        move |_| plan_selected_installed(ui.clone(), OperationRequest::Update)
    });
    ui.installed_remove.connect_clicked({
        let ui = ui.clone();
        move |_| plan_selected_installed(ui.clone(), OperationRequest::Remove)
    });
    ui.appimage_import.connect_clicked({
        let ui = ui.clone();
        move |_| plan_appimage_install(ui.clone())
    });
    refresh_history_button.connect_clicked({
        let ui = ui.clone();
        move |_| refresh_history(ui.clone())
    });
    ui.history_list.connect_row_selected({
        let ui = ui.clone();
        move |_, row| {
            if let Some(row) = row {
                show_history_row(ui.clone(), row.index() as usize);
            }
        }
    });
    ui.cancel_button.connect_clicked({
        let ui = ui.clone();
        move |_| cancel_selected_operation(ui.clone())
    });

    let keys = gtk4::EventControllerKey::new();
    keys.connect_key_pressed({
        let ui = ui.clone();
        move |_, key, _, state| {
            if !state.contains(gtk4::gdk::ModifierType::CONTROL_MASK) {
                return glib::Propagation::Proceed;
            }
            match key {
                gtk4::gdk::Key::_1 => ui.stack.set_visible_child_name("catalog"),
                gtk4::gdk::Key::_2 => ui.stack.set_visible_child_name("installed"),
                gtk4::gdk::Key::_3 => {
                    ui.stack.set_visible_child_name("history");
                    refresh_history(ui.clone());
                }
                gtk4::gdk::Key::f => {
                    ui.stack.set_visible_child_name("catalog");
                    ui.search_entry.grab_focus();
                }
                gtk4::gdk::Key::i => plan_selected_catalog(ui.clone(), OperationRequest::Install),
                gtk4::gdk::Key::u => plan_selected_catalog(ui.clone(), OperationRequest::Update),
                gtk4::gdk::Key::r => plan_selected_catalog(ui.clone(), OperationRequest::Remove),
                gtk4::gdk::Key::x => cancel_selected_operation(ui.clone()),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        }
    });
    ui.window.add_controller(keys);
}

fn handle_events(ui: Ui, rx: mpsc::Receiver<UiEvent>) {
    glib::timeout_add_local(Duration::from_millis(100), move || {
        while let Ok(event) = rx.try_recv() {
            match event {
                UiEvent::SearchDone(Ok(rows)) => {
                    ui.state.borrow_mut().catalog_rows = rows;
                    render_catalog(ui.clone());
                    set_status(
                        ui.clone(),
                        "Busca real concluída. Selecione um resultado para planejar.",
                    );
                    set_busy(ui.clone(), false);
                }
                UiEvent::SearchDone(Err(error)) => operation_error(ui.clone(), "busca", &error),
                UiEvent::ScanDone { rows, scan_warning } => {
                    if let Some(warning) = scan_warning {
                        set_status(
                            ui.clone(),
                            &format!("Inventário preservado; scan reportou: {warning}"),
                        );
                    }
                    match rows {
                        Ok(rows) => {
                            ui.state.borrow_mut().installed_rows = rows;
                            render_installed(ui.clone());
                            set_status(ui.clone(), "Inventário real atualizado.");
                        }
                        Err(error) => operation_error(ui.clone(), "inventário", &error),
                    }
                    set_busy(ui.clone(), false);
                }
                UiEvent::HistoryDone(Ok(rows)) => {
                    ui.state.borrow_mut().history_rows = rows;
                    render_history(ui.clone());
                }
                UiEvent::HistoryDone(Err(error)) => {
                    operation_error(ui.clone(), "histórico", &error)
                }
                UiEvent::PlanDone {
                    description,
                    result,
                } => {
                    set_busy(ui.clone(), false);
                    match result {
                        Ok(plan) => show_plan_confirmation(ui.clone(), description, plan),
                        Err(error) => operation_error(ui.clone(), "planejamento", &error),
                    }
                }
                UiEvent::SubmitStarted(Ok(operation_id)) => {
                    set_busy(ui.clone(), false);
                    ui.state.borrow_mut().active_operation = Some(operation_id.clone());
                    set_status(
                        ui.clone(),
                        &format!("Operação {operation_id} enviada; acompanhando progresso real."),
                    );
                    refresh_history(ui.clone());
                }
                UiEvent::SubmitStarted(Err(error)) => {
                    ui.state.borrow_mut().active_operation = None;
                    operation_error(ui.clone(), "submissão/autorização", &error);
                }
                UiEvent::OperationProgress(operation) => {
                    set_status(ui.clone(), &format_operation(&operation));
                }
                UiEvent::OperationTerminal(operation) => {
                    set_busy(ui.clone(), false);
                    ui.state.borrow_mut().active_operation = None;
                    set_status(ui.clone(), &format_operation(&operation));
                    refresh_history(ui.clone());
                    refresh_inventory(ui.clone());
                }
                UiEvent::CancelDone(Ok(message)) => {
                    set_status(ui.clone(), &message);
                    refresh_history(ui.clone());
                }
                UiEvent::CancelDone(Err(error)) => {
                    operation_error(ui.clone(), "cancelamento", &error)
                }
            }
        }
        ControlFlow::Continue
    });
}

fn set_busy(ui: Ui, busy: bool) {
    ui.state.borrow_mut().busy = busy;
    if busy {
        ui.spinner.start();
    } else {
        ui.spinner.stop();
    }
    for button in [
        &ui.install_button,
        &ui.update_button,
        &ui.remove_button,
        &ui.base_button,
        &ui.installed_update,
        &ui.installed_remove,
        &ui.appimage_import,
        &ui.cancel_button,
    ] {
        button.set_sensitive(!busy);
    }
}

fn set_status(ui: Ui, text: &str) {
    ui.status.set_text(text);
}

fn operation_error(ui: Ui, context: &str, error: &str) {
    set_busy(ui.clone(), false);
    set_status(
        ui,
        &format!("{context} falhou sem operação simulada: {error}"),
    );
}

fn format_operation(operation: &OperationRow) -> String {
    let detail = operation
        .outcome_detail
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(|value| format!(" — {value}"))
        .unwrap_or_default();
    format!(
        "Operação {}: {} / {}{}",
        operation.operation_id, operation.status, operation.phase, detail
    )
}

fn provider_selection(ui: &Ui) -> (&'static str, String, String) {
    let index = ui.provider_combo.selected() as usize;
    let (id, _) = PROVIDERS.get(index).copied().unwrap_or(PROVIDERS[0]);
    if id == "flatpak" {
        let scope = if ui.scope_combo.selected() == 1 {
            "system"
        } else {
            "user"
        };
        (
            "flatpak",
            scope.into(),
            ui.remote_entry.text().trim().to_string(),
        )
    } else {
        (id, "system".into(), String::new())
    }
}

fn start_search(ui: Ui) {
    if ui.state.borrow().busy {
        return;
    }
    let (provider, scope, remote) = provider_selection(&ui);
    let term = ui.search_entry.text().trim().to_string();
    if term.is_empty() {
        set_status(ui, "Informe um termo de busca.");
        return;
    }
    if provider == "flatpak" && remote.is_empty() {
        set_status(ui, "Flatpak exige remote explícito.");
        return;
    }
    set_busy(ui.clone(), true);
    set_status(
        ui.clone(),
        "Executando busca real no provider selecionado...",
    );
    let args = catalog_args(provider, &scope, &remote, &term);
    spawn_catalog(ui, args, provider.into(), scope, remote);
}

fn spawn_catalog(ui: Ui, args: Vec<String>, provider: String, scope: String, remote: String) {
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let result =
            run_cli(&cli, &args).map(|json| parse_catalog(&json, &provider, &scope, &remote));
        let _ = tx.send(UiEvent::SearchDone(result));
    });
}

fn clear_list(list: &gtk4::ListBox) {
    while let Some(row) = list.first_child() {
        list.remove(&row);
    }
}

fn render_catalog(ui: Ui) {
    clear_list(&ui.catalog_list);
    let rows = ui.state.borrow().catalog_rows.clone();
    if rows.is_empty() {
        ui.catalog_details
            .set_text("Nenhum resultado real encontrado.");
    }
    let mut first_list_row: Option<gtk4::ListBoxRow> = None;
    for row in rows {
        let title = format!(
            "{} {} {}{}",
            row.provider,
            row.name,
            row.version.as_deref().unwrap_or(""),
            if row.installed { " [instalado]" } else { "" }
        );
        let row_label = label(&title);
        row_label.set_margin_start(8);
        row_label.set_margin_end(8);
        row_label.set_margin_top(6);
        row_label.set_margin_bottom(6);
        let list_row = gtk4::ListBoxRow::new();
        list_row.set_child(Some(&row_label));
        if first_list_row.is_none() {
            first_list_row = Some(list_row.clone());
        }
        ui.catalog_list.append(&list_row);
    }
    if let Some(row) = first_list_row {
        ui.catalog_list.select_row(Some(&row));
    }
}

fn show_catalog_row(ui: Ui, index: usize) {
    let Some(row) = ui.state.borrow().catalog_rows.get(index).cloned() else {
        return;
    };
    ui.catalog_details.set_text(&format!(
        "Nome/ref: {}\nProvider: {}\nEscopo: {}\nOrigem/remote: {}\nVersão: {}\nInstalado: {}\nResumo: {}\n\nA ação usa o nome/ref exato exibido. Plano, autorização e confirmação acontecem antes da mutação.",
        row.reference.as_deref().unwrap_or(&row.name),
        row.provider,
        row.scope,
        row.remote.as_deref().unwrap_or("nativa"),
        row.version.as_deref().unwrap_or("não reportada"),
        row.installed,
        row.summary.as_deref().unwrap_or("sem resumo")
    ));
}

fn selected_catalog(ui: &Ui) -> Option<PackageRow> {
    let row = ui.catalog_list.selected_row()?;
    ui.state
        .borrow()
        .catalog_rows
        .get(row.index() as usize)
        .cloned()
}

fn selected_installed(ui: &Ui) -> Option<InstalledRow> {
    let row = ui.installed_list.selected_row()?;
    ui.state
        .borrow()
        .installed_rows
        .get(row.index() as usize)
        .cloned()
}

fn selected_history(ui: &Ui) -> Option<OperationRow> {
    let row = ui.history_list.selected_row()?;
    ui.state
        .borrow()
        .history_rows
        .get(row.index() as usize)
        .cloned()
}

fn plan_selected_catalog(ui: Ui, request: OperationRequest) {
    let Some(row) = selected_catalog(&ui) else {
        set_status(ui, "Selecione um resultado do catálogo.");
        return;
    };
    match plan_args_for_package(&row, &request) {
        Ok(args) => request_plan(ui, args, format!("{:?} {}", request, row.name)),
        Err(error) => operation_error(ui, "seleção", &error),
    }
}

fn plan_pacman_update_system(ui: Ui) {
    let (provider, _, _) = provider_selection(&ui);
    if provider != "pacman" {
        set_status(ui, "Atualização completa da base é validada somente para Pacman nesta GUI; selecione Pacman system.");
        return;
    }
    request_plan(
        ui,
        pacman_update_system_args(),
        "atualização completa da base Pacman".into(),
    );
}

fn plan_selected_installed(ui: Ui, request: OperationRequest) {
    let Some(row) = selected_installed(&ui) else {
        set_status(ui, "Selecione uma instalação observada.");
        return;
    };
    match plan_args_for_installed(&row, &request) {
        Ok(args) => request_plan(ui, args, format!("{:?} {}", request, row.native_id)),
        Err(error) => operation_error(ui, "seleção", &error),
    }
}

fn plan_appimage_install(ui: Ui) {
    let path = ui.appimage_entry.text().trim().to_string();
    if !path.starts_with('/') || !path.ends_with(".AppImage") {
        set_status(
            ui,
            "Informe caminho absoluto de uma AppImage .AppImage; nenhuma importação foi planejada.",
        );
        return;
    }
    request_plan(
        ui,
        appimage_install_args(&path),
        format!("importação AppImage {path}"),
    );
}

fn request_plan(ui: Ui, args: Vec<String>, description: String) {
    if ui.state.borrow().busy {
        return;
    }
    set_busy(ui.clone(), true);
    set_status(
        ui.clone(),
        "Gerando plano real; nenhuma mutação foi iniciada...",
    );
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let result = run_cli(&cli, &args).and_then(parse_plan);
        let _ = tx.send(UiEvent::PlanDone {
            description,
            result,
        });
    });
}

fn show_plan_confirmation(ui: Ui, description: String, plan: PlanData) {
    let dialog = gtk4::Window::new();
    dialog.set_title(Some("Revisar plano antes de autorizar"));
    dialog.set_transient_for(Some(&ui.window));
    dialog.set_modal(true);
    dialog.set_default_size(760, 560);
    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    root.set_margin_start(14);
    root.set_margin_end(14);
    root.set_margin_top(14);
    root.set_margin_bottom(14);
    let summary = format!(
        "{}\nPlano: {}\nAção: {}\nAlvo: {}\nOrigem: {}\n\nEfeitos:\n- {}\n\nPrecondições:\n- {}\n\nConfirmar envia o plano ao serviço, que pode solicitar autenticação Polkit. Cancelar não envia nada.",
        description,
        plan.id,
        plan.action,
        plan.target,
        plan.origin.as_deref().unwrap_or("não reportada"),
        plan.effects.join("\n- "),
        plan.preconditions.join("\n- ")
    );
    let text = label(&summary);
    root.append(&scrolled(&text));
    let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    buttons.set_halign(gtk4::Align::End);
    let cancel = gtk4::Button::with_label("Cancelar sem enviar");
    let confirm = gtk4::Button::with_label("Confirmar origem/efeitos e enviar");
    confirm.add_css_class("suggested-action");
    buttons.append(&cancel);
    buttons.append(&confirm);
    root.append(&buttons);
    dialog.set_child(Some(&root));
    confirm.grab_focus();
    cancel.connect_clicked({
        let dialog = dialog.clone();
        let ui = ui.clone();
        move |_| {
            set_status(
                ui.clone(),
                "Plano cancelado pelo usuário; nenhuma operação foi enviada.",
            );
            dialog.close();
        }
    });
    confirm.connect_clicked({
        let dialog = dialog.clone();
        let ui = ui.clone();
        move |_| {
            dialog.close();
            submit_plan(ui.clone(), plan.clone());
        }
    });
    dialog.present();
}

fn submit_plan(ui: Ui, plan: PlanData) {
    set_busy(ui.clone(), true);
    set_status(
        ui.clone(),
        "Enviando plano confirmado ao serviço; aguarde autorização/polkit...",
    );
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<String, String> {
            let mut file = tempfile::NamedTempFile::new()
                .map_err(|e| format!("falha ao criar plano temporário seguro: {e}"))?;
            let content =
                serde_json::to_string_pretty(&plan.envelope).map_err(|e| e.to_string())?;
            use std::io::Write;
            file.write_all(content.as_bytes())
                .map_err(|e| format!("falha ao gravar plano temporário: {e}"))?;
            let path = file.path().to_path_buf();
            let args = vec![
                "--json".to_string(),
                "submit".to_string(),
                path.to_string_lossy().to_string(),
                "--yes".to_string(),
            ];
            let submitted = run_cli(&cli, &args)?;
            let operation_id = submitted["data"]["submission"]["operation_id"]
                .as_str()
                .ok_or("submissão sem operation_id")?
                .to_string();
            Ok(operation_id)
        })();
        let _ = tx.send(UiEvent::SubmitStarted(result.clone()));
        let Ok(operation_id) = result else {
            return;
        };
        let mut last = String::new();
        loop {
            let args = vec![
                "--json".to_string(),
                "operation".to_string(),
                "get".to_string(),
                operation_id.clone(),
            ];
            match run_cli(&cli, &args)
                .ok()
                .and_then(|json| parse_operation_view(&json))
            {
                Some(operation) => {
                    let state = format!(
                        "{}:{}:{:?}",
                        operation.status, operation.phase, operation.outcome_detail
                    );
                    if state != last {
                        last = state;
                        if terminal_status(&operation.status) {
                            let _ = tx.send(UiEvent::OperationTerminal(operation));
                            break;
                        }
                        let _ = tx.send(UiEvent::OperationProgress(operation));
                    }
                }
                None => {
                    let operation = OperationRow {
                        operation_id: operation_id.clone(),
                        provider: String::new(),
                        scope: String::new(),
                        action: String::new(),
                        target_key: String::new(),
                        status: "Unknown".into(),
                        phase: "Reconnecting".into(),
                        cancel_requested: false,
                        outcome_detail: Some(
                            "IPC temporariamente indisponível; GUI continuará reconectando".into(),
                        ),
                    };
                    let _ = tx.send(UiEvent::OperationProgress(operation));
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

fn refresh_inventory(ui: Ui) {
    if ui.state.borrow().busy {
        return;
    }
    set_busy(ui.clone(), true);
    set_status(ui.clone(), "Executando scan real sem elevação...");
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let scan_warning = run_cli(&cli, &["--json".into(), "scan".into()])
            .err()
            .map(|error| error.to_string());
        let rows =
            run_cli(&cli, &["--json".into(), "list".into()]).map(|json| parse_installed(&json));
        let _ = tx.send(UiEvent::ScanDone { rows, scan_warning });
    });
}

fn render_installed(ui: Ui) {
    clear_list(&ui.installed_list);
    let rows = ui.state.borrow().installed_rows.clone();
    if rows.is_empty() {
        ui.installed_details.set_text(
            "Nenhuma instalação visível no inventário; execute scan ou verifique erro reportado.",
        );
    }
    for row in rows {
        let title = format!(
            "{} — {}:{} {}{}",
            row.app_name,
            row.provider,
            row.scope,
            row.native_id,
            row.version.as_deref().unwrap_or("")
        );
        let row_label = label(&title);
        row_label.set_margin_start(8);
        row_label.set_margin_end(8);
        row_label.set_margin_top(6);
        row_label.set_margin_bottom(6);
        let list_row = gtk4::ListBoxRow::new();
        list_row.set_child(Some(&row_label));
        ui.installed_list.append(&list_row);
    }
}

fn show_installed_row(ui: Ui, index: usize) {
    let Some(row) = ui.state.borrow().installed_rows.get(index).cloned() else {
        return;
    };
    ui.installed_details.set_text(&format!(
        "Aplicativo: {} ({})\nProvider: {}\nEscopo: {}\nID nativo: {}\nLocalizador: {}\nVersão: {}\nOrigem: {}\nOwner uid: {}\n\nAções são habilitadas somente quando existe plano CLI/backend validado; caso contrário o motivo é exibido.",
        row.app_name,
        row.app_id,
        row.provider,
        row.scope,
        row.native_id,
        row.locator,
        row.version.as_deref().unwrap_or("não reportada"),
        row.origin.as_deref().unwrap_or("não reportada"),
        row.owner_uid.map(|uid| uid.to_string()).unwrap_or_else(|| "system".into())
    ));
}

fn refresh_history(ui: Ui) {
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let result = run_cli(
            &cli,
            &[
                "--json".into(),
                "operation".into(),
                "list".into(),
                "--limit".into(),
                "50".into(),
            ],
        )
        .map(|json| parse_operations(&json));
        let _ = tx.send(UiEvent::HistoryDone(result));
    });
}

fn render_history(ui: Ui) {
    clear_list(&ui.history_list);
    let rows = ui.state.borrow().history_rows.clone();
    if rows.is_empty() {
        ui.history_details
            .set_text("Nenhuma operação registrada ou serviço IPC indisponível.");
    }
    for row in rows {
        let title = format!("{} {} {}", row.operation_id, row.action, row.status);
        let row_label = label(&title);
        row_label.set_margin_start(8);
        row_label.set_margin_end(8);
        row_label.set_margin_top(6);
        row_label.set_margin_bottom(6);
        let list_row = gtk4::ListBoxRow::new();
        list_row.set_child(Some(&row_label));
        ui.history_list.append(&list_row);
    }
}

fn show_history_row(ui: Ui, index: usize) {
    let Some(row) = ui.state.borrow().history_rows.get(index).cloned() else {
        return;
    };
    let cancellation = if terminal_status(&row.status) {
        "terminal; cancelamento indisponível"
    } else if row.cancel_requested {
        "cancelamento já solicitado"
    } else {
        "cancelamento limitado disponível conforme fase/provider"
    };
    ui.history_details.set_text(&format!(
        "Operação: {}\nProvider/escopo: {}:{}\nAção: {}\nAlvo: {}\nEstado: {} / {}\nDetalhe: {}\nCancelamento: {}\n\nA GUI pode ser fechada; use este histórico para reconectar e acompanhar o estado durável.",
        row.operation_id,
        row.provider,
        row.scope,
        row.action,
        row.target_key,
        row.status,
        row.phase,
        row.outcome_detail.as_deref().unwrap_or("sem detalhe"),
        cancellation
    ));
}

fn cancel_selected_operation(ui: Ui) {
    let Some(row) = selected_history(&ui) else {
        set_status(ui, "Selecione uma operação no histórico.");
        return;
    };
    if terminal_status(&row.status) {
        set_status(ui, "Operação já está terminal; cancelamento não é fingido.");
        return;
    }
    let cli = ui.cli.as_ref().clone();
    let tx = ui.tx.clone();
    std::thread::spawn(move || {
        let result = run_cli(
            &cli,
            &[
                "--json".into(),
                "operation".into(),
                "cancel".to_string(),
                row.operation_id.clone(),
            ],
        )
        .map(|json| {
            json["data"]["operation"]["outcome"]
                .as_str()
                .map(|outcome| format!("Cancelamento de {}: {}", row.operation_id, outcome))
                .unwrap_or_else(|| format!("Cancelamento de {} enviado", row.operation_id))
        });
        let _ = tx.send(UiEvent::CancelDone(result));
    });
}
