use super::{SlideApp, Tokens, Ui, json, run};
use crate::icons;

/// A short reminder of the syntax, under the editor.
const CHEATSHEET: &str = "Nodes: A[box]  B(round)  C([pill])  D{decision}  E((circle))  F[(database)]\n\
Edges: -->  ---  -.->  ==>  -->|label|  -- label -->\n\
Groups: subgraph id [Title] … end    Style: classDef c fill:#fde;  A:::c";

/// The Mermaid pane: the selected diagram's text in an editor. Apply (or Ctrl+Enter) redraws the
/// diagram; a text with a problem says where, and is not applied.
pub(super) fn mermaid(app: &mut SlideApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let Some((gid, source)) = app.session.active().and_then(deckcraft_engine::cmd::mermaid::selected) else {
        ui.label("Select a Mermaid diagram to edit its text.");
        ui.add_space(6.0);
        if ui.button("Insert a Mermaid diagram").clicked() {
            run(app, "insert.mermaid", json!({}));
        }
        return;
    };
    let editor = egui::Id::unique(("mermaid_source", gid.0));
    // Take the diagram's text when another diagram is selected, or when it changed (undo, a
    // command) while the draft had no edits of its own.
    let (did, draft, base) = &app.ui.mermaid_draft;
    if *did != gid.0 || (*base != source && draft == base) {
        app.ui.mermaid_draft = (gid.0, source.clone(), source.clone());
    }
    let (_, mut draft, mut base) = std::mem::take(&mut app.ui.mermaid_draft);

    let focused = ui.ctx().memory(|m| m.has_focus(editor));
    let apply_key = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    let caption = ui.label(egui::RichText::new("Flowchart text").color(t.text_dim));
    ui.add_space(2.0);
    ui.add(egui::TextEdit::multiline(&mut draft).id(editor).code_editor().desired_rows(14).desired_width(f32::INFINITY)).labelled_by(caption.id);

    if app.ui.mermaid_check.0 != draft {
        app.ui.mermaid_check = (draft.clone(), deckcraft_engine::cmd::mermaid::validate(&draft).err());
    }
    let problem = app.ui.mermaid_check.1.clone();
    let changed = draft != source;
    ui.add_space(4.0);
    match &problem {
        Some(p) => {
            ui.label(egui::RichText::new(format!("⚠ {p}")).color(icons::RED));
        }
        None if changed => {
            ui.label(egui::RichText::new("Ready to apply (Ctrl+Enter)").color(t.text_dim));
        }
        None => {
            ui.label(egui::RichText::new("Up to date").color(t.text_dim));
        }
    }
    ui.add_space(4.0);
    let mut apply = apply_key && changed && problem.is_none();
    ui.horizontal(|ui| {
        apply |= ui.add_enabled(changed && problem.is_none(), egui::Button::new("Apply")).clicked();
        if ui.add_enabled(changed, egui::Button::new("Revert")).clicked() {
            draft.clone_from(&source);
        }
    });
    if apply && app.run("mermaid.edit", json!({"id": gid.0, "source": draft})).is_ok() {
        base.clone_from(&draft);
    } else if !changed {
        base.clone_from(&source);
    }
    ui.add_space(10.0);
    ui.label(egui::RichText::new(CHEATSHEET).monospace().small().color(t.text_dim));
    app.ui.mermaid_draft = (gid.0, draft, base);
}
