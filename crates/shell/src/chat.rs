//! The conversation with Gemini. The assistant only ever gets what is written or said here.
use crate::app::{file, App, Tick};
use crate::jobs::{Link, Msg};
use crate::overlay::{grows_from, Panel, Slot};
use crate::state::*;
use crate::views::topic;
use smooth_core::config::{Config, Island};
use smooth_core::date::{clock, minutes, Date};
use smooth_core::edit::TextBox;
use smooth_core::gemini::{self, Block, Ear, Heard, Stream, Trouble, Who};
use smooth_core::i18n::{self, tr};
use smooth_platform::util::thread;
use smooth_platform::voice::{self, Deaf};
use smooth_platform::{keys, secret, web, wins};
use std::cell::RefCell;
use std::sync::atomic::{
    AtomicU64,
    Ordering::{Relaxed, SeqCst},
};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl Field {
    /// Shown as dots, and never copied out.
    pub fn secret(self) -> bool {
        matches!(self, Field::WifiPassword | Field::GeminiKey)
    }
}

/// How many messages are kept. Older ones are of no use to anybody, and measuring them takes time.
const MOST: usize = 200;
/// How long its key has to be down before it is about talking, in milliseconds.
pub const HOLD: u64 = 500;

/// One message.
pub struct Said {
    pub who: Who,
    pub text: String,
    pub blocks: Vec<Block>,
    /// How high each block is at a width; measured once.
    pub high: RefCell<(f32, Vec<f32>)>,
}
impl Said {
    pub fn new(who: Who, text: &str) -> Said {
        let mut s = Said { who, text: String::new(), blocks: vec![], high: Default::default() };
        s.add(text);
        s
    }
    fn add(&mut self, text: &str) {
        self.text.push_str(text);
        // What the user writes means what it says.
        self.blocks = if self.who == Who::User { vec![Block::Text(self.text.clone())] } else { gemini::blocks(&self.text) };
        self.high.take();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Rest,
    /// To the microphone; `true` once somebody speaks.
    Listening(bool),
    /// Turning what was said into words.
    Hearing,
    /// Waiting for the first word of the answer.
    Thinking,
    Answering,
    /// Reading the answer aloud.
    Speaking,
}

#[derive(Default)]
pub struct Chat {
    pub said: Vec<Said>,
    pub doing: Doing,
    /// Why the last question has no answer, or none that is complete.
    pub trouble: Option<Wrong>,
    /// It was the answer that failed, not the recording.
    pub unanswered: bool,
    /// There is a key.
    pub key: bool,
    /// The question was spoken, so the answer is too.
    aloud: bool,
    /// Asked without the chat open: on which screen it opens with the answer.
    pub unseen: Option<isize>,
    /// It has opened with an answer, and nobody has touched it yet.
    pub by_itself: bool,
}
impl Chat {
    /// Another language or typeface: everything has another size.
    pub fn measure_again(&self) {
        self.said.iter().for_each(|s| drop(s.high.take()));
    }
    /// From the first sound until there is an answer.
    pub fn glows(&self) -> bool {
        // One that is only heard is there once it is read.
        matches!(self.doing, Doing::Listening(_) | Doing::Hearing | Doing::Thinking) || self.doing == Doing::Answering && self.unseen.is_some()
    }
    fn push(&mut self, s: Said) {
        self.said.push(s);
        let over = self.said.len().saturating_sub(MOST);
        self.said.drain(..over);
    }
    /// Whether the last question can be asked once more.
    pub fn again(&self) -> bool {
        // Not when it was the recording that failed: then the last question has its answer.
        self.doing == Doing::Rest && self.unanswered && self.trouble.is_some() && self.said.iter().any(|s| s.who == Who::User)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wrong {
    Answer(Trouble),
    Ear(Deaf),
    /// The microphone works, but nobody spoke.
    Silence,
}
impl Wrong {
    pub fn text(&self) -> String {
        match self {
            Wrong::Answer(t) => match t {
                Trouble::Key => tr("Google does not accept this key. A new one can take a minute to start working."),
                Trouble::Denied => tr("This key may not use Gemini"),
                Trouble::Model => tr("There is no such model. Choose another one in the settings."),
                Trouble::Limit => tr("The limit of this key is used up for now"),
                Trouble::Busy => tr("Google is busy. Try again in a moment."),
                Trouble::Refused => tr("Gemini does not want to answer this"),
                Trouble::Long => tr("The answer became too long and ends here"),
                Trouble::Broken => tr("The answer was cut off"),
                Trouble::Offline => tr("No connection to Google"),
                Trouble::Other(e) => e,
            },
            Wrong::Ear(Deaf::None) => tr("No microphone found"),
            Wrong::Ear(Deaf::Forbidden) => tr("Windows does not let Smooth use the microphone"),
            Wrong::Ear(Deaf::Other(e)) => e,
            Wrong::Silence => tr("I heard nothing"),
        }
        .to_string()
    }
}

/// What can be done in the chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Listen, or have heard enough.
    Talk,
    Stop,
    New,
    /// Ask the last question once more.
    Again,
    Copy(String),
    ForgetKey,
}

/// What comes back from the work done elsewhere.
pub enum News {
    /// Somebody speaks.
    Voice,
    /// The recording is over.
    Recorded,
    /// These were the words.
    Asked(String),
    /// More of the answer.
    Text(String),
    Done(Option<Trouble>),
    Wrong(Wrong),
    /// Read to the end.
    Quiet,
    /// There is no voice to read it.
    Mute,
}

/// Only the newest piece of work counts; the others find out by looking at this.
static TURN: AtomicU64 = AtomicU64::new(0);
/// The recording the user has ended by hand.
static ENOUGH: AtomicU64 = AtomicU64::new(0);
fn begin() -> u64 {
    TURN.fetch_add(1, SeqCst) + 1
}
fn current(turn: u64) -> bool {
    TURN.load(SeqCst) == turn
}
/// Whatever is being recorded, asked or read aloud: no more of it.
pub fn hush() {
    begin();
}

pub fn key_file() -> std::path::PathBuf {
    file("gemini.key")
}

/// How long to leave Google alone when it is busy, each time before asking once more.
const PAUSES: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(3)];

/// Ask Google; `news` hears the answer while it is being written.
fn ask(model: &str, body: &str, turn: u64, mut news: impl FnMut(String)) -> Option<Trouble> {
    patiently(turn, &PAUSES, || {
        let mut begun = false;
        let end = ask_once(model, body, turn, |t| {
            begun = true;
            news(t);
        });
        (begun, end)
    })
}
/// Asks again when Google was busy, unless the answer had begun or nobody waits for it any more.
fn patiently(turn: u64, pauses: &[Duration], mut once: impl FnMut() -> (bool, Option<Trouble>)) -> Option<Trouble> {
    for pause in pauses {
        let (begun, end) = once();
        if begun || end != Some(Trouble::Busy) {
            return end;
        }
        let since = Instant::now();
        while since.elapsed() < *pause && current(turn) {
            std::thread::sleep(Duration::from_millis(50).min(*pause));
        }
        if !current(turn) {
            return end;
        }
    }
    once().1
}
fn ask_once(model: &str, body: &str, turn: u64, mut news: impl FnMut(String)) -> Option<Trouble> {
    let Some(key) = secret::load(&key_file()) else { return Some(Trouble::Key) };
    let mut stream = Stream::default();
    let (mut new, mut told) = (String::new(), None::<Instant>);
    let answer = web::post(&gemini::url(model), &[("x-goog-api-key", &key), ("Content-Type", "application/json")], body.as_bytes(), |b| {
        new += &stream.feed(b);
        // The first words at once, then not more often than anybody can read.
        if !new.is_empty() && told.is_none_or(|t| t.elapsed() > Duration::from_millis(80)) {
            news(std::mem::take(&mut new));
            told = Some(Instant::now());
        }
        current(turn)
    });
    let end = match answer {
        Err(_) if told.is_none() && new.is_empty() => Some(Trouble::Offline),
        Err(_) => Some(Trouble::Broken),
        Ok((200, _)) => {
            let (rest, end) = stream.finish();
            new += &rest;
            end
        }
        Ok((code, body)) => Some(gemini::trouble(code, &String::from_utf8_lossy(&body))),
    };
    if !new.is_empty() {
        news(new);
    }
    end
}

fn answer(link: &Link, model: String, body: String) {
    let (link, turn) = (link.clone(), begin());
    thread("gemini", move || {
        let end = ask(&model, &body, turn, |t| link.send(Msg::Gemini(turn, News::Text(t))));
        link.send(Msg::Gemini(turn, News::Done(end)));
    });
}

fn listen(link: &Link, model: String) {
    let (link, turn) = (link.clone(), begin());
    thread("microphone", move || {
        let tell = |n| link.send(Msg::Gemini(turn, n));
        let (mut ear, mut sound, mut spoke, mut end) = (Ear::default(), Vec::<i16>::new(), false, Heard::More);
        let begun = Instant::now();
        // Judged in pieces of a tenth of a second.
        let piece = voice::RATE as usize / 10;
        let mut judged = 0;
        let r = voice::listen(|new| {
            sound.extend_from_slice(new);
            while end == Heard::More && sound.len() - judged >= piece {
                let s = &sound[judged..judged + piece];
                judged += piece;
                end = ear.hear(s.iter().map(|x| (*x as f32 / 32768.0).abs()).sum::<f32>() / piece as f32, 0.1);
            }
            if ear.said() && !spoke {
                spoke = true;
                tell(News::Voice);
            }
            // A microphone that sends nothing at all must not keep us here.
            let stuck = sound.is_empty() && begun.elapsed() > Duration::from_secs(5);
            end == Heard::More && !stuck && current(turn) && ENOUGH.load(SeqCst) != turn
        });
        if !current(turn) {
            return;
        }
        if let Err(e) = r {
            return tell(News::Wrong(Wrong::Ear(e)));
        }
        if !ear.said() {
            return tell(News::Wrong(Wrong::Silence));
        }
        tell(News::Recorded);
        let mut text = String::new();
        let end = ask(&model, &gemini::dictation(&gemini::wav(&sound, voice::RATE)), turn, |t| text += &t);
        tell(match (gemini::words(&text), end) {
            (Some(t), None | Some(Trouble::Long)) => News::Asked(t),
            // Nothing written down is not a fault of the connection.
            (None, None | Some(Trouble::Broken)) => News::Wrong(Wrong::Silence),
            (_, Some(e)) => News::Wrong(Wrong::Answer(e)),
        });
    });
}

fn read(link: &Link, text: String) {
    let (link, turn, language) = (link.clone(), begin(), i18n::tag());
    thread("voice", move || {
        // Without a voice the answer is still there to be read.
        let said = voice::say(&text, language, || current(turn));
        link.send(Msg::Gemini(turn, if said.is_ok() { News::Quiet } else { News::Mute }));
    });
}

impl App {
    /// The chat stays where it is when something else is used.
    pub fn stays(&self) -> bool {
        self.panel() == Some(&What::Gemini) && (self.st.cfg.gemini.stay || self.st.chat.by_itself) && !self.soft
    }
    pub fn stays_at(&self, slot: Slot) -> bool {
        self.stays() && (slot == Slot::Pop || matches!(slot, Slot::Bar(i) if grows_from(&self.st, &What::Gemini) == Some(i)))
    }
    /// Another window is about to come forward: what is open goes, except for a chat that may stay.
    pub fn close_for_window(&mut self) {
        if self.stays() {
            self.close_menu();
            self.set_field(None);
        } else {
            self.close(false);
        }
    }

    pub fn chat(&mut self, d: Do) {
        match d {
            Do::Talk => match self.st.chat.doing {
                Doing::Listening(_) => ENOUGH.store(TURN.load(SeqCst), SeqCst),
                Doing::Rest | Doing::Speaking if self.st.chat.key => {
                    self.st.chat.trouble = None;
                    self.doing(Doing::Listening(false));
                    crate::uia::announce(self, tr("Listening…"));
                    listen(&self.link, self.st.cfg.gemini.model.clone());
                }
                _ => {}
            },
            Do::Stop => self.stop_chat(),
            Do::New => {
                self.stop_chat();
                (self.st.chat.said, self.st.chat.trouble) = (vec![], None);
                self.set_field(Some(Field::Gemini));
                self.dirty |= topic::GEMINI;
            }
            Do::Again if self.st.chat.again() => {
                // Half an answer goes; the question stays.
                let last = self.st.chat.said.iter().rposition(|s| s.who == Who::User).map_or(0, |i| i + 1);
                self.st.chat.said.truncate(last);
                self.question();
            }
            Do::Again => {}
            Do::Copy(t) => {
                if self.copy(&t) {
                    self.say(tr("Copied"), &t);
                }
            }
            Do::ForgetKey => {
                self.stop_chat();
                let gone = std::fs::remove_file(key_file());
                self.st.chat.key = key_file().is_file();
                if let (true, Err(e)) = (self.st.chat.key, gone) {
                    self.say(tr("That did not work"), &e.to_string());
                }
                self.dirty |= topic::GEMINI | topic::VIEW;
                self.take_keys();
            }
        }
    }
    fn doing(&mut self, d: Doing) {
        self.st.chat.doing = d;
        self.reveal = true;
        self.dirty |= topic::GEMINI;
    }
    /// Nothing is recorded, awaited or read any more.
    pub fn stop_chat(&mut self) {
        if self.st.chat.doing != Doing::Rest {
            hush();
            self.doing(Doing::Rest);
            if self.st.chat.unseen.take().is_some() {
                self.aside();
            }
        }
    }
    /// Nobody is listened to, or spoken to, by something that is not there. An answer may still arrive.
    pub fn stop_voice(&mut self) {
        self.st.chat.by_itself = false;
        if matches!(self.st.chat.doing, Doing::Listening(_) | Doing::Hearing | Doing::Speaking) {
            self.stop_chat();
        }
    }
    /// Keys that mean something in the chat; `false` for the others.
    pub fn chat_key(&mut self, k: VIRTUAL_KEY, ctrl: bool) -> bool {
        if self.panel() != Some(&What::Gemini) || self.shown.menu.is_some() || !self.st.chat.key {
            return false;
        }
        let by = match k {
            VK_M if ctrl => {
                self.chat(Do::Talk);
                return true;
            }
            VK_ESCAPE if !matches!(self.st.chat.doing, Doing::Rest) => {
                self.stop_chat();
                return true;
            }
            // The spoken question is over.
            VK_RETURN if matches!(self.st.chat.doing, Doing::Listening(_)) && self.focus.is_none() => {
                self.chat(Do::Talk);
                return true;
            }
            _ if self.focus.is_some() => return false,
            VK_UP => -60.0,
            VK_DOWN => 60.0,
            VK_PRIOR => -380.0,
            VK_NEXT => 380.0,
            _ => return false,
        };
        if let Some((n, slot)) = self.front() {
            let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                let what = s.what.clone();
                s.page.nudge(cx, &what, by)
            });
        }
        true
    }
    /// Send what was written.
    pub fn write_to_gemini(&mut self, text: &str) {
        if text.is_empty() || !self.st.chat.key || !matches!(self.st.chat.doing, Doing::Rest | Doing::Speaking) {
            return;
        }
        self.st.drafts.insert(Field::Gemini, TextBox::default());
        self.dirty |= topic::EDIT;
        self.st.chat.push(Said::new(Who::User, text));
        self.st.chat.aloud = false;
        self.question();
    }
    /// Ask what stands at the end of the conversation.
    fn question(&mut self) {
        self.st.chat.trouble = None;
        self.doing(Doing::Thinking);
        let now = smooth_platform::util::local_now();
        let day = Date::of(now);
        let name = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][day.weekday() % 7];
        let talk: Vec<_> = self.st.chat.said.iter().map(|s| (s.who, s.text.as_str())).collect();
        let body = gemini::question(&talk, &format!("{name}, {}, {}", day.key(), clock(minutes(now), true)), i18n::tag());
        answer(&self.link, self.st.cfg.gemini.model.clone(), body);
    }

    pub fn gemini(&mut self, turn: u64, n: News) {
        if !current(turn) {
            return;
        }
        match n {
            News::Voice => self.doing(Doing::Listening(true)),
            News::Recorded => self.doing(Doing::Hearing),
            News::Asked(t) => {
                self.st.chat.push(Said::new(Who::User, &t));
                self.st.chat.aloud = self.st.cfg.gemini.speak;
                self.question();
            }
            News::Text(t) => {
                match self.st.chat.said.last_mut() {
                    Some(s) if self.st.chat.doing == Doing::Answering && s.who == Who::Gemini => s.add(&t),
                    _ => self.st.chat.push(Said::new(Who::Gemini, &t)),
                }
                self.st.chat.doing = Doing::Answering;
                self.dirty |= topic::GEMINI;
                if !self.only_heard() {
                    self.show_answer();
                }
            }
            News::Done(end) => {
                let answered = self.st.chat.doing == Doing::Answering;
                self.st.chat.doing = Doing::Rest;
                self.st.chat.unanswered = end.is_some();
                self.st.chat.trouble = end.map(Wrong::Answer);
                self.dirty |= topic::GEMINI;
                let text = self.st.chat.said.last().filter(|_| answered).map_or(String::new(), |s| gemini::spoken(&s.blocks));
                match &self.st.chat.trouble {
                    Some(w) => crate::uia::announce(self, &w.text()),
                    None => crate::uia::announce(self, &text),
                }
                let fine = self.st.chat.trouble.is_none() && !text.trim().is_empty();
                if !(fine && self.only_heard()) {
                    self.show_answer();
                }
                // To an empty room there is nothing to say.
                let there = self.panel() == Some(&What::Gemini) || self.st.chat.unseen.is_some();
                if there && self.st.chat.aloud && fine {
                    self.st.chat.doing = Doing::Speaking;
                    read(&self.link, text);
                }
            }
            News::Wrong(w) => {
                crate::uia::announce(self, &w.text());
                self.st.chat.unanswered = false;
                self.doing(Doing::Rest);
                if w == Wrong::Silence && self.st.chat.unseen.take().is_some() {
                    // Not worth a window.
                    self.say("Gemini", &w.text());
                    self.aside();
                    return;
                }
                self.st.chat.trouble = Some(w);
                self.show_answer();
            }
            News::Quiet => {
                self.st.chat.doing = Doing::Rest;
                self.dirty |= topic::GEMINI;
                if self.st.chat.unseen.take().is_some() {
                    self.aside();
                }
            }
            News::Mute => {
                self.st.chat.doing = Doing::Rest;
                self.dirty |= topic::GEMINI;
                self.show_answer();
            }
        }
    }

    /// A key was typed or pasted: put it away safely, and the assistant on the bar.
    pub fn save_key(&mut self, text: &str) {
        let Some(key) = gemini::key(text) else {
            if !text.trim().is_empty() {
                self.say(tr("That does not look like a key"), "");
            }
            return;
        };
        if let Err(e) = secret::save(&key_file(), key) {
            return self.say(tr("That did not work"), &e.to_string());
        }
        self.st.drafts.remove(&Field::GeminiKey);
        self.set_field(None);
        self.st.chat.key = true;
        self.st.chat.trouble = None;
        self.set(|c| c.bar.show_gemini(true));
        self.take_keys();
        self.dirty |= topic::GEMINI | topic::VIEW;
        if self.panel() == Some(&What::Gemini) {
            self.set_field(Some(Field::Gemini));
        }
    }
    /// Its shortcut depends on more than one setting.
    pub fn take_gemini_key(&mut self, was: &Config) {
        let wanted = |c: &Config| (c.gemini.shortcut, c.bar.zone(Island::Gemini).is_some());
        if wanted(was) != wanted(&self.st.cfg) {
            self.take_keys();
        }
    }
    pub fn gemini_key_up(&mut self) {
        // Otherwise it was held, and that has been dealt with.
        if self.waiting(Tick::Gemini) {
            self.cancel(Tick::Gemini);
            self.gemini_key();
        }
    }
    /// The shortcut was held: listen, and leave everything else as it is until there is an answer.
    pub fn gemini_held(&mut self) {
        if !keys::GEMINI_HELD.load(Relaxed) {
            // It was short; we were busy.
            return self.gemini_key();
        }
        let here = self.here();
        let open = self.panel() == Some(&What::Gemini);
        // Nobody is recorded without seeing it.
        let star = self.screen(here).is_some_and(|s| s.island(Island::Gemini).is_some());
        if open || !star || !self.st.chat.key || self.st.chat.doing == Doing::Answering {
            if !open {
                self.open(What::Gemini, Some(here), None);
            }
            return self.chat(Do::Talk);
        }
        self.chat(Do::Talk);
        self.st.chat.unseen = Some(here);
        self.aside();
    }
    /// Whether the voice is enough for the answer that is coming.
    fn only_heard(&self) -> bool {
        self.st.chat.unseen.is_some() && self.st.chat.aloud && self.st.cfg.gemini.only_heard
    }
    /// The answer to a question asked without the chat: open it, but leave the keyboard to whoever has it.
    fn show_answer(&mut self) {
        let Some(monitor) = self.st.chat.unseen.take() else { return };
        let monitor = if self.screen(monitor).is_some() { monitor } else { self.here() };
        if self.panel() == Some(&What::Switcher) {
            // After that.
            let from = self.screen(monitor).and_then(|s| s.island(Island::Gemini)).unwrap_or_default();
            self.resume = Some(Panel { what: What::Gemini, monitor, from });
        } else {
            let hands_off = std::mem::replace(&mut self.run.hands_off, true);
            self.open(What::Gemini, Some(monitor), None);
            self.run.hands_off = hands_off;
            self.set_field(None);
        }
        self.st.chat.by_itself = true;
        self.aside();
    }
    /// The shortcut: open it, bring the keyboard to it, or close it.
    pub fn gemini_key(&mut self) {
        let here = self.here();
        let ours = self.screen(self.st.monitor).is_some_and(|s| s.input == wins::foreground());
        if self.is_open(&What::Gemini, here) && (ours || self.run.hands_off) {
            self.close(true);
        } else if let Some(h) = self.screen(here).map(|s| s.input).filter(|_| self.is_open(&What::Gemini, here)) {
            self.keep_open(h);
            self.set_field(Some(Field::Gemini));
        } else {
            self.open(What::Gemini, Some(here), None);
        }
    }
}

/// Used by the pictures for the docs.
pub fn example(st: &mut State, name: &str) {
    st.chat.key = name != "gemini-setup";
    if !matches!(name, "gemini" | "gemini-listening" | "gemini-trouble" | "gemini-forbidden") {
        return;
    }
    st.chat.push(Said::new(Who::User, "How do I see which service listens on port 443?"));
    st.chat.push(Said::new(
        Who::Gemini,
        "Ask `ss` for the listening sockets and filter by port:\n\n```bash\nsudo ss -tlnp 'sport = :443'\n```\n\n- **-t** only TCP, **-l** only listening\n- **-n** numbers instead of names\n- **-p** the process, which needs `sudo`\n\nThen look at the service itself:\n\n```bash\nsystemctl status nginx\n```",
    ));
    st.chat.push(Said::new(Who::User, "Thanks! And its log?"));
    match name {
        "gemini-listening" => st.chat.doing = Doing::Listening(true),
        "gemini-forbidden" => st.chat.trouble = Some(Wrong::Ear(Deaf::Forbidden)),
        "gemini-trouble" => (st.chat.trouble, st.chat.unanswered) = (Some(Wrong::Answer(Trouble::Limit)), true),
        _ => st.chat.doing = Doing::Thinking,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_conversation_does_not_grow_forever() {
        let mut c = Chat::default();
        (0..MOST + 5).for_each(|i| c.push(Said::new(Who::User, &i.to_string())));
        assert_eq!((c.said.len(), c.said[0].text.as_str()), (MOST, "5"));
    }
    #[test]
    fn a_failed_recording_does_not_cost_an_answer() {
        let mut c = Chat { trouble: Some(Wrong::Silence), ..Default::default() };
        c.push(Said::new(Who::User, "a"));
        c.push(Said::new(Who::Gemini, "b"));
        assert!(!c.again());
        (c.trouble, c.unanswered) = (Some(Wrong::Answer(Trouble::Busy)), true);
        assert!(c.again());
    }
    #[test]
    fn it_glows_until_there_is_an_answer() {
        let glows = |doing| Chat { doing, ..Default::default() }.glows();
        assert!([Doing::Listening(false), Doing::Listening(true), Doing::Hearing, Doing::Thinking].into_iter().all(glows));
        assert!(![Doing::Rest, Doing::Answering, Doing::Speaking].into_iter().any(glows));
        assert!(Chat { doing: Doing::Answering, unseen: Some(1), ..Default::default() }.glows(), "nothing to see of it yet");
    }
    #[test]
    fn only_answers_are_read_as_markdown() {
        assert_eq!(Said::new(Who::User, "# *.txt*").blocks, [Block::Text("# *.txt*".into())]);
        let mut s = Said::new(Who::Gemini, "**a");
        *s.high.borrow_mut() = (10.0, vec![1.0]);
        s.add("b**\n- c");
        assert_eq!(s.blocks.len(), 2);
        assert!(s.high.borrow().1.is_empty(), "measured again");
    }
    // One test, because there is only one turn for all of them.
    #[test]
    fn what_was_stopped_is_not_heard_any_more() {
        let turn = begin();
        let asked = |turn, answers: &[(bool, Option<Trouble>)]| {
            let mut n = 0;
            let end = patiently(turn, &[Duration::ZERO; 2], || {
                n += 1;
                answers[n - 1].clone()
            });
            (n, end)
        };
        let busy = (false, Some(Trouble::Busy));
        assert_eq!(asked(turn, &[busy.clone(), (true, None)]), (2, None));
        assert_eq!(asked(turn, &[busy.clone(), busy.clone(), busy.clone()]), (3, Some(Trouble::Busy)), "not forever");
        assert_eq!(asked(turn, &[(true, Some(Trouble::Busy))]), (1, Some(Trouble::Busy)), "no answer twice");
        assert_eq!(asked(turn, &[(false, Some(Trouble::Limit))]), (1, Some(Trouble::Limit)), "asking more does not help");
        hush();
        assert_eq!(asked(turn, &[busy]), (1, Some(Trouble::Busy)), "nobody waits for it");
        let turn = begin();
        assert!(current(turn));
        hush();
        assert!(!current(turn));
    }
}
