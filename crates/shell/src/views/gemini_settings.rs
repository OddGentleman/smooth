//! The settings of the assistant.
use super::*;
use crate::chat::Do;
use smooth_core::gemini;

/// What everybody should know before they ask it something.
pub const NOTE: &str = "What you ask Gemini, and your voice while you talk to it, goes to Google. With a free key Google may use it to improve its products, so keep passwords and customer data out of it. The conversation is forgotten when Smooth closes.";

pub fn island(on: bool) -> Act {
    Act::Set(Rc::new(move |c| c.bar.show_gemini(!on)))
}
fn key(l: &mut List) {
    let on = l.ui.st.cfg.gemini.shortcut;
    l.toggle("Win+C", tr("Opens Gemini, and so does the Copilot key. Hold it to talk without opening the chat."), on, |c| c.gemini.shortcut ^= true);
}
/// On the page of the shortcuts.
pub fn shortcuts(l: &mut List) {
    key(l);
    l.button("Ctrl+M", tr("Talk to Gemini"), tr("Open"), Act::Open(What::Gemini));
}
pub fn rows(l: &mut List) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    l.section(tr("Access"));
    if st.chat.key {
        l.button(tr("API key"), tr("Stored encrypted on this PC"), tr("Remove"), Act::Gemini(Do::ForgetKey));
    } else {
        l.field(tr("API key"), tr("Stored encrypted on this PC"), Field::GeminiKey, tr("Paste the key here"));
        l.button(tr("Get a key"), tr("Free, from Google AI Studio"), tr("Open"), Act::Url(gemini::KEYS.into()));
    }
    l.field(tr("Model"), tr("Empty for the newest fast one"), Field::GeminiModel, gemini::MODEL);
    l.section(tr("Behaviour"));
    let on = cfg.bar.order.contains(&Island::Gemini);
    l.switch(tr("Show this island"), "", on, island(on));
    key(l);
    l.toggle(tr("Stay open next to other windows"), "", cfg.gemini.stay, |c| c.gemini.stay ^= true);
    l.toggle(tr("Read answers aloud"), tr("When the question was spoken"), cfg.gemini.speak, |c| c.gemini.speak ^= true);
    if cfg.gemini.speak {
        l.toggle(tr("Keep the chat closed for spoken answers"), tr("After holding the key to talk. It still opens if something goes wrong."), cfg.gemini.only_heard, |c| c.gemini.only_heard ^= true);
    }
    l.section(tr("Privacy"));
    l.note(tr(NOTE));
}
