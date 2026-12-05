//! The Mermaid pane driven like a person would: type in the editor, see problems, apply.

use deckcraft_engine::Session;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};

fn harness(app: SlideApp) -> Harness<'static, SlideApp> {
    Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    )
}

fn source(h: &Harness<'_, SlideApp>) -> String {
    deckcraft_engine::cmd::mermaid::selected(h.state().session.active().unwrap()).unwrap().1
}

fn node_names(h: &Harness<'_, SlideApp>) -> Vec<String> {
    let st = h.state().session.active().unwrap();
    let (id, _) = deckcraft_engine::cmd::mermaid::selected(st).unwrap();
    st.shape(id).unwrap().children().iter().filter(|c| c.name.starts_with("Mermaid node")).map(|c| c.name.clone()).collect()
}

/// Click into the editor, go to the end and type.
fn type_at_end(h: &mut Harness<'_, SlideApp>, text: &str) {
    let editor = h.query_all_by_role(Role::MultilineTextInput).next().map(|n| n.rect()).unwrap();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: editor.center(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    h.event(egui::Event::Text(text.into()));
}

#[test]
fn pane_edits_apply_and_problems_block_apply() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s.execute("insert.mermaid", &json!({"source": "flowchart TD\nA --> B"})).unwrap();
    let mut app = SlideApp::new(s, Services::default());
    app.ui.pane = Some("mermaid".into());
    let mut h = harness(app);
    h.run_steps(3);
    assert!(h.query_by_label("Up to date").is_some());
    assert!(h.query_all_by_label("Mermaid").count() >= 2, "the pane's title and the contextual Mermaid tab");

    // Type a new edge at the end and apply with the button.
    type_at_end(&mut h, "\nB --> C{Done?}");
    h.run_steps(3);
    assert!(h.query_by_label_contains("Ready to apply").is_some());
    assert_eq!(source(&h), "flowchart TD\nA --> B", "nothing changes before Apply");
    h.get_by_label("Apply").click();
    h.run_steps(3);
    assert_eq!(source(&h), "flowchart TD\nA --> B\nB --> C{Done?}");
    assert_eq!(node_names(&h).len(), 3);

    // A broken line is reported and Ctrl+Enter does not apply it.
    type_at_end(&mut h, "\nC D");
    h.run_steps(3);
    assert!(h.query_by_label_contains("line 4").is_some(), "the problem is shown with its line");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(node_names(&h).len(), 3);

    // Revert brings back the diagram's text; undo of the applied edit reaches the editor.
    h.get_by_label("Revert").click();
    h.run_steps(3);
    assert!(h.query_by_label("Up to date").is_some());
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(source(&h), "flowchart TD\nA --> B");
    assert!(h.query_by_label("Up to date").is_some());
}

#[test]
fn insert_ribbon_button_inserts_and_opens_the_pane() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let mut app = SlideApp::new(s, Services::default());
    app.ui.tab = "Insert".into();
    let mut h = harness(app);
    h.run_steps(3);
    h.get_by_label("Mermaid").click();
    h.run_steps(4);
    assert_eq!(h.state().ui.pane.as_deref(), Some("mermaid"));
    assert_eq!(source(&h), deckcraft_engine::cmd::mermaid::SAMPLE);
}
