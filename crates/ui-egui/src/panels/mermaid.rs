use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Gap, Props as _, Show as _, ShowContainer as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::style::Span;
use craft::ui::text::TextField;

use super::{SlideApp, Ui, json, run};

/// A short reminder of the syntax, under the editor.
const CHEATSHEET: &str = "Nodes: A[box]  B(round)  C([pill])  D{decision}  E((circle))  F[(database)]\n\
Edges: -->  ---  -.->  ==>  -->|label|  -- label -->\n\
Groups: subgraph id [Title] … end    Style: classDef c fill:#fde;  A:::c";

/// The Mermaid pane: the selected diagram's text in an editor. Apply redraws the
/// diagram; a text with a problem says where, and is not applied.
pub(super) fn mermaid(app: &mut SlideApp, ui: &mut Ui) {
    let Some((gid, source)) = app.session.active().and_then(deckcraft_engine::cmd::mermaid::selected) else {
        Stack::new().sizing(Sizing::FillWidth).gap(Gap::Row).show(ui, |ui, _| {
            Text::new(tl!("Select a Mermaid diagram to edit its text.")).show(ui);
            if Button::new(tl!("Insert a Mermaid diagram")).show(ui).clicked() {
                run(app, "insert.mermaid", json!({}));
            }
        });
        return;
    };
    // Take the diagram's text when another diagram is selected, or when it changed (undo, a
    // command) while the draft had no edits of its own.
    let (did, draft, base) = &app.ui.mermaid_draft;
    if *did != gid.0 || (*base != source && draft == base) {
        app.ui.mermaid_draft = (gid.0, source.clone(), source.clone());
    }
    let (_, mut draft, mut base) = std::mem::take(&mut app.ui.mermaid_draft);

    let mut apply = false;
    Stack::new().sizing(Sizing::FillWidth).gap(Gap::Row).show(ui, |ui, _| {
        TextField::new(tl!("Flowchart text"), Bind::bound(&mut draft))
            .id_salt(("mermaid_source", gid.0))
            .mono()
            .lines(14)
            .max_lines(30)
            .tab_inserts(true)
            .sizing(Sizing::FillWidth)
            .show(ui);

        if app.ui.mermaid_check.0 != draft {
            app.ui.mermaid_check = (draft.clone(), deckcraft_engine::cmd::mermaid::validate(&draft).err());
        }
        let problem = app.ui.mermaid_check.1.clone();
        let changed = draft != source;
        match &problem {
            Some(p) => Text::new(format!("⚠ {p}")).show(ui),
            None if changed => Text::new(tl!("Ready to apply")).shade(Shade::Muted).show(ui),
            None => Text::new(tl!("Up to date")).shade(Shade::Muted).show(ui),
        };
        Row::new().gap(Gap::Tight).show(ui, |ui, _| {
            apply |= Button::new(tl!("Apply")).enabled(changed && problem.is_none()).show(ui).clicked();
            if Button::new(tl!("Revert")).enabled(changed).show(ui).clicked() {
                draft.clone_from(&source);
            }
        });
        let mut hint = Span::new(CHEATSHEET);
        hint.mono = true;
        hint.muted = true;
        Text::styled(vec![hint]).show(ui);
    });
    let changed = draft != source;
    if apply && app.run("mermaid.edit", json!({"id": gid.0, "source": draft})).is_ok() {
        base.clone_from(&draft);
    } else if !changed {
        base.clone_from(&source);
    }
    app.ui.mermaid_draft = (gid.0, draft, base);
}
