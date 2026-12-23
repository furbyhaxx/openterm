use hobel::{col, row, text, El};

use crate::state::library_ui::SnippetPrompt;
use crate::state::State;
use crate::theme::Ui;
use crate::views::modals::backdrop;
use crate::views::ui::{button, form_field, ts, Tone};

/// The values a snippet asks for before it goes to its terminal.
pub fn snippet_prompt_modal(prompt: &SnippetPrompt, ui: &Ui) -> El {
    let verb = prompt.mode.verb();
    let mut fields = col().w_full().gap(12.0);
    for (i, (name, edit)) in prompt.vars.iter().zip(&prompt.inputs).enumerate() {
        fields = fields.child(
            form_field(format!("snip-var/{i}"), name.clone(), edit, ui, move |s| {
                let ui = &mut s.library.snippets;
                match ui.prompt.as_mut().and_then(|p| p.inputs.get_mut(i)) {
                    Some(input) => input,
                    None => &mut ui.spare,
                }
            })
            .input(|input| input.on_submit(|s: &mut State, _| s.submit_snippet_prompt()))
            .build(),
        );
    }
    backdrop(
        col()
            .key("snippet-prompt")
            .w_full()
            .max_w(440.0)
            .padding(20.0)
            .radius(18.0)
            .fill(ui.surface)
            .gap(14.0)
            .role("dialog")
            .label(format!("{verb} {}", prompt.label))
            .on_escape(|s: &mut State, _| s.library.snippets.prompt = None)
            .child(text(format!("{verb}: {}", prompt.label)).font(ts(18.0, 700.0)).color(ui.text))
            .child(
                text(format!("In {}", prompt.session_title))
                    .font(ts(13.0, 400.0))
                    .color(ui.text_muted),
            )
            .child(fields)
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(
                        button("snippet-prompt-cancel", "Cancel", Tone::Neutral, ui)
                            .grow(1.0)
                            .on_press(|s: &mut State| s.library.snippets.prompt = None),
                    )
                    .child(
                        button("snippet-prompt-run", verb, Tone::Primary, ui)
                            .grow(2.0)
                            .on_press(|s: &mut State| s.submit_snippet_prompt()),
                    ),
            ),
    )
}
