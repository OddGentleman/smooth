//! The chat with Gemini.
use crate::chat::{Do, Doing, Said, Wrong};
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::color::Color;
use smooth_core::gemini::{Block, Who, KEYS};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::voice::Deaf;

const W: f32 = 450.0;
const H: f32 = 620.0;
const PAD: f32 = 18.0;
const LINE: f32 = 42.0;
/// Letters of the conversation, and of code in it.
const TEXT: f32 = 13.5;
const CODE: f32 = 12.5;
/// Around the text of a question, and around code.
const IN: f32 = 12.0;
/// How much of the width a question may take.
const WIDE: f32 = 0.82;
/// The button that copies.
const COPY: f32 = 26.0;

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let w = W.min(ctx.w - 24.0);
    let h = if st.chat.key { H } else { 2.0 * PAD + 40.0 + 74.0 + sh.measure(tr(SETUP), 13.0, 400, Some(w - 2.0 * PAD)).1.ceil() + 24.0 + LINE + 10.0 + LINE };
    (w, h.min(ctx.h - 90.0))
}

/// The star on the bar. It glows while it listens and thinks.
pub fn island(ui: &mut Ui, r: Rect) {
    let glows = ui.st.chat.glows();
    ui.out.glow = glows.then(|| ui.p.area());
    let c = match ui.st.chat.doing {
        _ if glows => Color::WHITE,
        Doing::Rest => ui.c.text,
        _ => ui.c.accent,
    };
    ui.p.spark(r.center(19.0, 19.0), c);
}

/// Where Windows keeps who may listen.
const MICROPHONE: &str = "ms-settings:privacy-microphone";

const SETUP: &str = "Google gives keys away for free in AI Studio. Yours is stored encrypted, so that only you can use it on this PC.";

fn head(ui: &mut Ui, a: &mut Rect) {
    let c = ui.c;
    let mut head = a.cut_top(34.0);
    a.cut_top(6.0);
    ui.p.spark(head.cut_left(22.0).center(20.0, 20.0), c.accent);
    head.cut_left(9.0);
    let mut button = |ui: &mut Ui, glyph, label: &str, act| {
        ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), glyph, label, act).tip = Some(label.into());
    };
    button(ui, g::CLOSE, tr("Close"), Act::Close);
    button(ui, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Gemini)));
    let stay = ui.st.cfg.gemini.stay;
    let pin = if stay { tr("Close when I click elsewhere") } else { tr("Stay open next to other windows") };
    button(ui, if stay { g::UNPIN } else { g::PIN }, pin, Act::Set(std::rc::Rc::new(|c| c.gemini.stay ^= true)));
    if !ui.st.chat.said.is_empty() {
        button(ui, g::ADD, tr("New conversation"), Act::Gemini(Do::New));
    }
    ui.text("Gemini", head, 15.0, 600, c.text);
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let chat = &st.chat;
    let mut a = ui.p.area().inset(PAD, PAD - 4.0);
    head(ui, &mut a);
    if !chat.key {
        a.cut_top(14.0);
        ui.text(tr("Gemini needs a key"), a.cut_top(26.0), 17.0, 600, c.text);
        a.cut_top(6.0);
        let h = ui.para(tr(SETUP), a, 13.0, c.dim);
        a.cut_top(h.ceil() + 18.0);
        let mut r = a.cut_top(LINE);
        let save = tr("Save");
        let w = ui.p.measure(save, 13.0, 600) + 34.0;
        ui.button(r.cut_right(w), None, save, Kind::Primary, Act::Submit(Field::GeminiKey));
        r.cut_right(8.0);
        ui.field(r, Field::GeminiKey, tr("Paste the key here"), Some(g::LOCK), 13.0);
        a.cut_top(10.0);
        ui.button(a.cut_top(LINE - 6.0), Some(g::GLOBE), tr("Get a key"), Kind::Normal, Act::Url(KEYS.into()));
        return;
    }
    let mut line = a.cut_bottom(LINE);
    a.cut_bottom(10.0);
    // What it is doing at the moment takes the place of the field when there is nothing to type.
    let now = match chat.doing {
        Doing::Listening(_) => Some(tr("Listening…")),
        Doing::Hearing => Some(tr("Writing down what you said…")),
        _ => None,
    };
    let mut button = |ui: &mut Ui, glyph, label: &str, kind, act| {
        let r = line.cut_right(LINE);
        line.cut_right(6.0);
        ui.button(r, Some(glyph), "", kind, act).label = label.into();
        ui.out.spots.last_mut().unwrap().tip = Some(label.into());
    };
    match chat.doing {
        Doing::Listening(_) => {
            button(ui, g::SEND, tr("Send"), Kind::Primary, Act::Gemini(Do::Talk));
            button(ui, g::CLOSE, tr("Never mind"), Kind::Normal, Act::Gemini(Do::Stop));
        }
        Doing::Rest | Doing::Speaking => {
            button(ui, g::SEND, tr("Send"), Kind::Primary, Act::Submit(Field::Gemini));
            button(ui, g::MIC, &format!("{} (Ctrl+M)", tr("Talk")), Kind::Normal, Act::Gemini(Do::Talk));
            if chat.doing == Doing::Speaking {
                button(ui, g::MUTE, tr("Stop reading"), Kind::Normal, Act::Gemini(Do::Stop));
            }
        }
        _ => button(ui, g::STOP, tr("Stop"), Kind::Normal, Act::Gemini(Do::Stop)),
    }
    match now {
        Some(t) => {
            ui.p.fill(line, 14.0, c.well);
            let mut r = line.inset(14.0, 0.0);
            let heard = chat.doing == Doing::Listening(true);
            ui.p.icon(g::MIC, r.cut_left(18.0), 15.0, if heard { c.accent } else { c.dim });
            r.cut_left(8.0);
            ui.text(t, r, TEXT, 400, if heard { c.text } else { c.dim });
        }
        None => ui.field(line, Field::Gemini, tr("Ask Gemini"), None, TEXT),
    }
    if chat.said.is_empty() && chat.trouble.is_none() {
        let r = a.center(a.w, 120.0);
        ui.p.spark(rect(r.x, r.y, r.w, 40.0).center(38.0, 38.0), c.accent);
        ui.center(tr("What can I do for you?"), rect(r.x, r.y + 52.0, r.w, 24.0), 16.0, 600, c.text);
        ui.center(tr("Type a question, or talk with Ctrl+M"), rect(r.x, r.y + 78.0, r.w, 20.0), 12.5, 400, c.dim);
        return;
    }
    let h = pieces(st, ui.p.shared(), a.w).1;
    ui.out.body = Some((a, h));
    ui.out.stick = true;
}

/// Something in the conversation, and where.
enum Piece<'a> {
    Bubble,
    Part(&'a Block),
    /// Copies a whole answer.
    Copy(&'a Said),
    Waiting,
    Trouble(String),
    /// What can be done about it.
    Button(&'static str, Act),
}

/// How far in the text of an item stands.
fn inset(mark: &str, deep: u8) -> f32 {
    deep as f32 * 16.0 + if mark == "•" { 16.0 } else { 24.0 }
}
fn measure(sh: &Shared, b: &Block, w: f32) -> f32 {
    match b {
        Block::Head(t) => sh.measure(t, 14.0, 600, Some(w)).1,
        Block::Text(t) => sh.measure(t, TEXT, 400, Some(w)).1,
        Block::Item(m, t, deep) => sh.measure(t, TEXT, 400, Some(w - inset(m, *deep))).1,
        Block::Code(t) => sh.code_height(t, CODE, w - 2.0 * IN - COPY) + 2.0 * IN - 4.0,
    }
    .ceil()
}

fn pieces<'a>(st: &'a State, sh: &Shared, w: f32) -> (Vec<(Piece<'a>, Rect)>, f32) {
    let chat = &st.chat;
    // Clear of the mark on the right that shows where the scrolling is.
    let w = w - 6.0;
    let mut y = 4.0;
    let mut out = vec![];
    for (n, s) in chat.said.iter().enumerate() {
        let user = s.who == Who::User;
        let inner = if user { w * WIDE - 2.0 * IN } else { w };
        let mut high = s.high.borrow_mut();
        if high.0 != inner || high.1.len() != s.blocks.len() {
            *high = (inner, s.blocks.iter().map(|b| measure(sh, b, inner)).collect());
        }
        if n > 0 {
            y += 14.0;
        }
        if user {
            let h = high.1.first().copied().unwrap_or(0.0);
            // As wide as its longest line.
            let own = s.text.lines().map(|l| sh.measure(l, TEXT, 400, None).0).fold(0.0, f32::max).ceil() + 1.0;
            let bw = own.min(inner) + 2.0 * IN;
            let r = rect(w - bw, y, bw, h + 16.0);
            out.push((Piece::Bubble, r));
            out.extend(s.blocks.first().map(|b| (Piece::Part(b), rect(r.x + IN, y + 8.0, bw - 2.0 * IN, h))));
            y += r.h;
            continue;
        }
        for (i, (b, h)) in s.blocks.iter().zip(&high.1).enumerate() {
            y += match b {
                _ if i == 0 => 0.0,
                Block::Head(_) => 12.0,
                Block::Item(..) => 5.0,
                _ => 9.0,
            };
            out.push((Piece::Part(b), rect(0.0, y, w, *h)));
            y += h;
        }
        let busy = chat.doing == Doing::Answering && n + 1 == chat.said.len();
        if !busy && !s.blocks.is_empty() {
            y += 2.0;
            out.push((Piece::Copy(s), rect(-6.0, y, COPY, COPY)));
            y += COPY;
        }
    }
    if chat.doing == Doing::Thinking {
        y += 14.0;
        out.push((Piece::Waiting, rect(0.0, y, w, 22.0)));
        y += 22.0;
    }
    if let Some(wrong) = &chat.trouble {
        let t = wrong.text();
        y += 12.0;
        let h = sh.measure(&t, 13.0, 400, Some(w)).1.ceil();
        out.push((Piece::Trouble(t), rect(0.0, y, w, h)));
        y += h;
        let help = match wrong {
            Wrong::Ear(Deaf::Forbidden) => Some((tr("Open settings"), Act::Url(MICROPHONE.into()))),
            _ => chat.again().then(|| (tr("Try again"), Act::Gemini(Do::Again))),
        };
        if let Some((label, act)) = help {
            y += 8.0;
            let bw = sh.measure(label, 13.0, 600, None).0 + 32.0;
            out.push((Piece::Button(label, act), rect(0.0, y, bw, 32.0)));
            y += 32.0;
        }
    }
    (out, y + 8.0)
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let w = ui.p.area().w;
    let copy = |ui: &mut Ui, r: Rect, t: &str| {
        ui.p.icon(g::COPY, r, 12.5, ui.c.faint);
        ui.spot(r, tr("Copy"), 8.0, Act::Gemini(Do::Copy(t.into())));
    };
    for (p, r) in pieces(st, ui.p.shared(), w).0 {
        match p {
            Piece::Bubble => ui.p.fill(r, 15.0, c.accent.alpha(0.18)),
            Piece::Part(Block::Head(t)) => {
                let style = smooth_compose::TextStyle { wrap: true, ..Ui::style(14.0, 600, c.text, smooth_compose::Align::Left) };
                ui.p.text(t, rect(r.x, r.y, r.w, r.h + 1.0), style)
            }
            Piece::Part(Block::Text(t)) => drop(ui.para(t, r, TEXT, c.text)),
            Piece::Part(Block::Item(m, t, deep)) => {
                let x = inset(m, *deep);
                if m == "•" {
                    ui.p.circle(r.x + x - 10.0, r.y + 9.5, 2.2, c.accent);
                } else {
                    ui.right(m, rect(r.x, r.y, x - 6.0, 18.0), TEXT - 0.5, 400, c.dim);
                }
                ui.para(t, rect(r.x + x, r.y, r.w - x, r.h), TEXT, c.text);
            }
            Piece::Part(Block::Code(t)) => {
                ui.p.fill(r, 11.0, c.well);
                ui.p.code(t, rect(r.x + IN, r.y + IN - 2.0, r.w - 2.0 * IN - COPY, r.h), CODE, c.text);
                copy(ui, rect(r.right() - COPY - 5.0, r.y + 5.0, COPY, COPY), t);
            }
            Piece::Copy(s) => copy(ui, r, &s.text),
            Piece::Waiting => {
                ui.p.spark(rect(r.x, r.y, 18.0, r.h).center(15.0, 15.0), c.accent);
                ui.text(tr("Thinking…"), rect(r.x + 26.0, r.y, r.w - 26.0, r.h), 13.0, 400, c.dim);
            }
            Piece::Trouble(t) => drop(ui.para(&t, r, 13.0, c.bad)),
            Piece::Button(label, act) => drop(ui.button(r, None, label, Kind::Normal, act)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_conversation_fits_and_nothing_lies_on_top_of_another() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        for name in ["gemini", "gemini-trouble", "gemini-forbidden"] {
            let mut st = State::new(Default::default(), look);
            crate::chat::example(&mut st, name);
            for w in [300.0, 414.0] {
                let (v, h) = pieces(&st, &sh, w);
                let solid: Vec<_> = v.iter().filter(|p| !matches!(p.0, Piece::Bubble)).map(|p| p.1).collect();
                assert!(solid.len() > 10);
                assert!(solid.iter().all(|r| r.right() <= w && r.bottom() <= h));
                let settings = v.iter().any(|p| matches!(&p.0, Piece::Button(_, Act::Url(u)) if u == MICROPHONE));
                assert_eq!(settings, name == "gemini-forbidden");
                assert!(solid.windows(2).all(|r| r[0].bottom() <= r[1].y), "{name} at {w}");
            }
        }
    }
}
