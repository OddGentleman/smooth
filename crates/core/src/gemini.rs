//! Gemini, the assistant: what it is asked and what it answers, without the network and the microphone.
use serde_json::{json, Value};

/// The newest quick model; Google moves this name along by itself.
pub const MODEL: &str = "gemini-flash-latest";
/// Where a key comes from.
pub const KEYS: &str = "https://aistudio.google.com/apikey";
/// How much of a conversation goes along with a question.
const TURNS: usize = 40;
const LETTERS: usize = 60_000;

/// The name of a model as it may stand in an address. Anything else means the usual one.
pub fn model(s: &str) -> &str {
    let s = s.trim();
    let s = s.strip_prefix("models/").unwrap_or(s);
    if !s.is_empty() && s.len() <= 80 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')) && !s.contains("..") {
        s
    } else {
        MODEL
    }
}
pub fn url(name: &str) -> String {
    format!("https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse", model(name))
}
/// Whether this can be a key at all. They come in several shapes, so only what cannot travel is refused.
pub fn key(s: &str) -> Option<&str> {
    let s = s.trim();
    (s.len() >= 20 && s.len() <= 400 && s.chars().all(|c| c.is_ascii_graphic())).then_some(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    User,
    Gemini,
}

/// A question with the conversation before it. `now` and `language` tell the assistant what it cannot know.
pub fn question(talk: &[(Who, &str)], now: &str, language: &str) -> String {
    let mut letters = 0;
    let first = talk.iter().rposition(|t| {
        letters += t.1.len();
        letters > LETTERS
    });
    // The latest one always goes, however long it is.
    let from = first.map_or(0, |i| i + 1).max(talk.len().saturating_sub(TURNS)).min(talk.len().saturating_sub(1));
    // A conversation begins with the user.
    let from = (from..talk.len()).find(|i| talk[*i].0 == Who::User).unwrap_or(from);
    let turns: Vec<Value> = talk[from..].iter().map(|(who, text)| json!({ "role": if *who == Who::User { "user" } else { "model" }, "parts": [{ "text": text }] })).collect();
    let rules = format!(
        "You are the assistant in the desktop bar of a Windows 11 computer. Your answers appear in a small window: be brief and to the point, and use only simple Markdown: short paragraphs, lists, code blocks, no tables. \
         Answer in the language of the question; if that is unclear, in the one with the code {language}. It is {now} where the user is. \
         You cannot see the screen or files, look things up online, or do anything on the computer; say so when it matters."
    );
    json!({ "systemInstruction": { "parts": [{ "text": rules }] }, "contents": turns }).to_string()
}
/// Asks for the words of a recording.
pub fn dictation(wav: &[u8]) -> String {
    let rules = "Write down exactly what is said in this recording, in the language it is said in, with punctuation. Do not answer it, translate it or add anything. If nobody speaks, reply with nothing but [silence].";
    json!({ "contents": [{ "role": "user", "parts": [{ "inlineData": { "mimeType": "audio/wav", "data": base64(wav) } }, { "text": rules }] }] }).to_string()
}
/// The words that came back for a recording, if there were any.
pub fn words(said: &str) -> Option<String> {
    let s = said.trim();
    (!s.is_empty() && !s.eq_ignore_ascii_case("[silence]") && !s.eq_ignore_ascii_case("[silence].")).then(|| s.to_string())
}

/// Why there is no answer, or not all of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The key is wrong, or so new that it does not work yet.
    Key,
    /// The key is not allowed to do this.
    Denied,
    /// There is no such model.
    Model,
    /// Asked too often, or the free share is used up.
    Limit,
    /// Google cannot answer right now.
    Busy,
    /// It may not talk about this.
    Refused,
    /// The answer ends here because it became too long.
    Long,
    /// It stopped in the middle, or said nothing.
    Broken,
    /// No connection.
    Offline,
    Other(String),
}

/// What a refusal with this HTTP status means.
pub fn trouble(status: u32, body: &str) -> Trouble {
    // An answer that should have been a stream may come as a list with one error in it, or as an event.
    let body = body.trim().trim_start_matches("data:");
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    let e = v.get(0).unwrap_or(&v).get("error").cloned().unwrap_or_default();
    let said = e["message"].as_str().unwrap_or("").trim();
    match status {
        400 if e.to_string().contains("API_KEY_INVALID") || said.contains("API key") => Trouble::Key,
        401 => Trouble::Key,
        403 => Trouble::Denied,
        404 => Trouble::Model,
        429 => Trouble::Limit,
        500..=599 => Trouble::Busy,
        _ if said.is_empty() => Trouble::Other(format!("HTTP {status}")),
        _ => Trouble::Other(said.chars().take(200).collect()),
    }
}

/// Puts an answer together from the pieces it arrives in, which may end anywhere, even inside a letter.
#[derive(Default)]
pub struct Stream {
    rest: Vec<u8>,
    any: bool,
    end: Option<Option<Trouble>>,
}
impl Stream {
    /// The words that are new.
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        self.rest.extend_from_slice(bytes);
        let mut out = String::new();
        while let Some(n) = self.rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.rest.drain(..=n).collect();
            self.line(&line, &mut out);
        }
        self.any |= !out.is_empty();
        out
    }
    fn line(&mut self, line: &[u8], out: &mut String) {
        let line = String::from_utf8_lossy(line);
        let Some(v) = line.strip_prefix("data:").and_then(|d| serde_json::from_str::<Value>(d.trim()).ok()) else { return };
        if v.get("error").is_some() {
            self.end = Some(Some(trouble(v["error"]["code"].as_u64().unwrap_or(0) as u32, &v.to_string())));
            return;
        }
        if v["promptFeedback"]["blockReason"].is_string() {
            self.end = Some(Some(Trouble::Refused));
        }
        let c = &v["candidates"][0];
        for p in c["content"]["parts"].as_array().into_iter().flatten() {
            // What it thinks to itself is not part of the answer.
            if p["thought"].as_bool() != Some(true) {
                out.push_str(p["text"].as_str().unwrap_or(""));
            }
        }
        match c["finishReason"].as_str() {
            None | Some("FINISH_REASON_UNSPECIFIED") => {}
            Some("STOP") => self.end = Some(None),
            Some("MAX_TOKENS") => self.end = Some(Some(Trouble::Long)),
            Some("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "LANGUAGE") => self.end = Some(Some(Trouble::Refused)),
            Some(_) => self.end = Some(Some(Trouble::Broken)),
        }
    }
    /// Nothing more comes. The words that were still waiting, and what was wrong, if anything.
    pub fn finish(mut self) -> (String, Option<Trouble>) {
        let mut out = String::new();
        let rest = std::mem::take(&mut self.rest);
        self.line(&rest, &mut out);
        let any = self.any || !out.is_empty();
        let end = match self.end {
            Some(None) if !any => Some(Trouble::Broken),
            Some(e) => e,
            None => Some(Trouble::Broken),
        };
        (out, end)
    }
}

/// A part of an answer, ready to be shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Head(String),
    Text(String),
    /// What stands before it, a number or a dot, and how deep it is.
    Item(String, String, u8),
    Code(String),
}
impl Block {
    pub fn text(&self) -> &str {
        match self {
            Block::Head(t) | Block::Text(t) | Block::Item(_, t, _) | Block::Code(t) => t,
        }
    }
}

/// The little of Markdown that answers are written in. Works on half an answer too.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut code: Option<(String, Vec<&str>)> = None;
    // Whether the next line still belongs to the block before it.
    let mut open = false;
    for line in text.lines() {
        let t = line.trim();
        if let Some((fence, lines)) = &mut code {
            if t.starts_with(fence.as_str()) && t.chars().all(|c| c == '`' || c == '~') {
                out.push(Block::Code(dedent(lines)));
                code = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if t.starts_with("```") || t.starts_with("~~~") {
            code = Some((t[..3].into(), vec![]));
            open = false;
            continue;
        }
        let rule = t.len() >= 3 && ['-', '*', '_'].iter().any(|r| t.chars().all(|c| c == *r || c == ' '));
        if t.is_empty() || rule {
            open = false;
            continue;
        }
        let deep = ((line.len() - line.trim_start().len()) / 2).min(3) as u8;
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(Block::Head(plain(t[hashes..].trim().trim_end_matches('#').trim_end())));
            open = false;
        } else if let Some(rest) = ["- ", "* ", "+ ", "• "].iter().find_map(|m| t.strip_prefix(m)) {
            out.push(Block::Item("•".into(), plain(rest.trim()), deep));
            open = true;
        } else if let Some((n, rest)) = numbered(t) {
            out.push(Block::Item(n.into(), plain(rest.trim()), deep));
            open = true;
        } else if t.starts_with('|') && t.ends_with('|') && t.len() > 1 {
            // It was asked for no tables; the cells of one still have to be told apart.
            if !t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                let cells: Vec<_> = t.trim_matches('|').split('|').map(|c| plain(c.trim())).collect();
                out.push(Block::Item("•".into(), cells.join(" · "), 0));
            }
            open = false;
        } else {
            let t = plain(t.trim_start_matches("> "));
            match out.last_mut() {
                Some(Block::Text(b) | Block::Item(_, b, _)) if open => {
                    b.push('\n');
                    b.push_str(&t);
                }
                _ => out.push(Block::Text(t)),
            }
            open = true;
        }
    }
    if let Some((_, lines)) = code {
        out.push(Block::Code(dedent(&lines)));
    }
    out.retain(|b| !b.text().is_empty());
    out
}
/// `12.` or `12)` and what follows.
fn numbered(t: &str) -> Option<(&str, &str)> {
    let n = t.bytes().take_while(u8::is_ascii_digit).count();
    let mark = t.get(n..n + 1)?;
    ((1..=3).contains(&n) && matches!(mark, "." | ")") && t[n + 1..].starts_with(' ')).then(|| t.split_at(n + 1))
}
/// Code in a list is set in; all of it by the same amount.
fn dedent(lines: &[&str]) -> String {
    let by = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start_matches(' ').len()).min().unwrap_or(0);
    lines.iter().map(|l| l.get(by..).unwrap_or("").replace('\t', "    ")).collect::<Vec<_>>().join("\n").trim_matches('\n').to_string()
}
/// Without the marks for bold, slanted and code. What is between backticks stays as it is.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let ticks = s.matches('`').count();
    for (i, part) in s.split('`').enumerate() {
        if i % 2 == 1 {
            if i < ticks {
                out.push_str(part);
                continue;
            }
            // One without another to close it.
            out.push('`');
        }
        let part = part.replace("**", "");
        let c: Vec<char> = part.chars().collect();
        let word = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(|c| !c.is_whitespace() && *c != '*');
        let mut inside = false;
        for (i, x) in c.iter().enumerate() {
            let (before, after) = (word(i.checked_sub(1)), word(Some(i + 1)));
            if *x == '*' && !inside && !before && after && c[i + 1..].iter().enumerate().any(|(k, y)| *y == '*' && word(Some(i + k))) {
                inside = true;
            } else if *x == '*' && inside && before {
                inside = false;
            } else {
                out.push(*x);
            }
        }
    }
    links(&out)
}
/// `[name](address)` as `name (address)`; an address that is its own name only once.
fn links(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(m) = rest.find("](") {
        let found = rest[..m].rfind('[').zip(rest[m..].find(')')).filter(|_| rest[m + 2..].starts_with("http"));
        let Some((a, z)) = found else {
            out.push_str(&rest[..m + 2]);
            rest = &rest[m + 2..];
            continue;
        };
        let (name, to) = (&rest[a + 1..m], &rest[m + 2..m + z]);
        out.push_str(&rest[..a]);
        out.push_str(&if name == to { to.to_string() } else { format!("{name} ({to})") });
        rest = &rest[m + z + 1..];
    }
    out + rest
}
/// What a voice should read: no code, which nobody wants to hear.
pub fn spoken(blocks: &[Block]) -> String {
    blocks.iter().filter(|b| !matches!(b, Block::Code(_))).map(Block::text).collect::<Vec<_>>().join("\n")
}

/// Sound as a WAV file: one channel, 16 bits.
pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let n = samples.len() as u32 * 2;
    let mut v = Vec::with_capacity(44 + n as usize);
    v.extend(b"RIFF");
    v.extend((36 + n).to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(1u16.to_le_bytes());
    v.extend(rate.to_le_bytes());
    v.extend((rate * 2).to_le_bytes());
    v.extend(2u16.to_le_bytes());
    v.extend(16u16.to_le_bytes());
    v.extend(b"data");
    v.extend(n.to_le_bytes());
    v.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    v
}
fn base64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// Listens for the end of what is said.
#[derive(Default)]
pub struct Ear {
    /// How loud it is here when nobody speaks.
    floor: Option<f32>,
    spoke: f32,
    quiet: f32,
    all: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Go on listening.
    More,
    Done,
    /// Nobody has said anything.
    Nothing,
}
impl Ear {
    /// The longest question, in seconds.
    pub const MOST: f32 = 90.0;
    /// The next `secs` seconds were this loud: the mean of the samples, 0–1.
    pub fn hear(&mut self, loud: f32, secs: f32) -> Heard {
        self.all += secs;
        let floor = *self.floor.get_or_insert(loud.min(0.02));
        // Down at once, up only slowly: speech must not become the new silence.
        self.floor = Some(if loud < floor { loud } else { floor + (loud - floor) * (secs * 0.01).min(1.0) });
        if loud > (floor * 2.8).max(0.006) {
            self.spoke += secs;
            self.quiet = 0.0;
        } else {
            self.quiet += secs;
        }
        let said = self.spoke >= 0.25;
        if said && self.quiet >= 1.6 || said && self.all >= Self::MOST {
            Heard::Done
        } else if !said && self.all >= 8.0 {
            Heard::Nothing
        } else {
            Heard::More
        }
    }
    /// Whether there was anything worth sending; asked when the user ends it.
    pub fn said(&self) -> bool {
        self.spoke >= 0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_real_names_get_into_the_address() {
        assert_eq!(model("gemini-3.8-flash"), "gemini-3.8-flash");
        assert_eq!(model(" models/gemini-4-neon "), "gemini-4-neon");
        for bad in ["", "a/b", "x?key=1", "../v1", "a b", "ą"] {
            assert_eq!(model(bad), MODEL);
        }
        assert!(url("x").ends_with("/v1beta/models/x:streamGenerateContent?alt=sse"));
    }
    #[test]
    fn keys_of_every_shape() {
        for good in ["AIzaAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", " AQ.Ab-_0123456789012345\r\n"] {
            assert_eq!(key(good), Some(good.trim()));
        }
        for bad in ["", "short", "two words that are long enough", "with\nX-Header: a line break in it"] {
            assert_eq!(key(bad), None);
        }
    }
    #[test]
    fn a_question_carries_the_conversation() {
        let v: Value = serde_json::from_str(&question(&[(Who::User, "a"), (Who::Gemini, "b"), (Who::User, "c \"d\"")], "Monday", "pl")).unwrap();
        let roles: Vec<_> = v["contents"].as_array().unwrap().iter().map(|c| c["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "model", "user"]);
        assert_eq!(v["contents"][2]["parts"][0]["text"], "c \"d\"");
        let rules = v["systemInstruction"]["parts"][0]["text"].as_str().unwrap();
        assert!(rules.contains("Monday") && rules.contains("code pl"));
    }
    #[test]
    fn long_conversations_lose_their_beginning() {
        let sent = |t: &[(Who, &str)]| serde_json::from_str::<Value>(&question(t, "", "")).unwrap()["contents"].as_array().unwrap().clone();
        let many: Vec<_> = (0..101).map(|i| (if i % 2 == 0 { Who::User } else { Who::Gemini }, "x")).collect();
        let v = sent(&many);
        assert_eq!((v.len(), &v[0]["role"]), (39, &json!("user")));
        let long = "y".repeat(LETTERS);
        assert_eq!(sent(&[(Who::User, "x"), (Who::Gemini, &long), (Who::User, "z")]).len(), 1);
        assert_eq!(sent(&[(Who::User, &(long.clone() + "y"))]).len(), 1, "a long question still goes");
        assert!(sent(&[]).is_empty());
    }
    #[test]
    fn answers_arrive_in_pieces() {
        let all = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hm\",\"thought\":true},{\"text\":\"Zażółć \"}]}}]}\r\n\r\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"gęślą\"}]},\"finishReason\":\"STOP\"}]}\r\n\r\n"
        );
        for n in [1, 7, 4096] {
            let mut s = Stream::default();
            let mut out = String::new();
            all.as_bytes().chunks(n).for_each(|c| out += &s.feed(c));
            let (rest, end) = s.finish();
            assert_eq!((out + &rest, end), ("Zażółć gęślą".into(), None), "in pieces of {n}");
        }
        // Without a line break at the end.
        let mut s = Stream::default();
        assert_eq!(s.feed(all.trim_end().as_bytes()), "Zażółć ");
        assert_eq!(s.finish(), ("gęślą".into(), None));
    }
    #[test]
    fn what_can_go_wrong_with_an_answer() {
        let end = |s: &str| {
            let mut x = Stream::default();
            x.feed(format!("data: {s}\n").as_bytes());
            x.finish().1
        };
        assert_eq!(end(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#), Some(Trouble::Refused));
        assert_eq!(end(r#"{"candidates":[{"content":{"parts":[{"text":"a"}]},"finishReason":"MAX_TOKENS"}]}"#), Some(Trouble::Long));
        assert_eq!(end(r#"{"candidates":[{"content":{"parts":[{"text":"a"}]}}]}"#), Some(Trouble::Broken), "cut off");
        assert_eq!(end(r#"{"candidates":[{"finishReason":"STOP"}]}"#), Some(Trouble::Broken), "nothing said");
        assert_eq!(end(r#"{"error":{"code":503,"message":"overloaded"}}"#), Some(Trouble::Busy));
        assert_eq!(end("nonsense"), Some(Trouble::Broken));
    }
    #[test]
    fn refusals_are_understood() {
        // As Google answers a wrong key.
        let bad = r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}"#;
        assert_eq!((trouble(400, bad), trouble(400, &format!("[{bad}]"))), (Trouble::Key, Trouble::Key));
        assert_eq!([401, 403, 404, 429, 500, 503].map(|s| trouble(s, "")), [Trouble::Key, Trouble::Denied, Trouble::Model, Trouble::Limit, Trouble::Busy, Trouble::Busy]);
        assert_eq!(trouble(400, r#"{"error":{"message":"Bad thing"}}"#), Trouble::Other("Bad thing".into()));
        assert_eq!(trouble(418, "<html>"), Trouble::Other("HTTP 418".into()));
    }
    #[test]
    fn markdown_becomes_blocks() {
        let text = "## Two *ways* ##\nFirst **line** with `a*b*c`\nsecond\n\n1. One\n2) Two\n   goes on\n- x\n  - y\n\n```bash\nls  -l\n\n  cd\n```\n---\nEnd";
        let t = |s: &str| s.to_string();
        assert_eq!(
            blocks(text),
            [
                Block::Head(t("Two ways")),
                Block::Text(t("First line with a*b*c\nsecond")),
                Block::Item(t("1."), t("One"), 0),
                Block::Item(t("2)"), t("Two\ngoes on"), 0),
                Block::Item(t("•"), t("x"), 0),
                Block::Item(t("•"), t("y"), 1),
                Block::Code(t("ls  -l\n\n  cd")),
                Block::Text(t("End")),
            ]
        );
        assert_eq!(spoken(&blocks("Do `x`:\n```\nx\n```\nDone")), "Do x:\nDone");
    }
    #[test]
    fn marks_that_mean_themselves_stay() {
        let one = |s: &str| blocks(s).iter().map(|b| b.text().to_string()).collect::<Vec<_>>().join("|");
        for same in ["2 * 3 * 4", "snake_case_name", "__init__", "a ` b", "#hashtag", "3.5 is a number", "x[0](y)", "*.txt and *.rs"] {
            assert_eq!(one(same), same);
        }
        assert_eq!(one("*really* and **so**"), "really and so");
        assert_eq!(one("see [the docs](https://a.b/c) or [https://a.b](https://a.b)"), "see the docs (https://a.b/c) or https://a.b");
        assert_eq!(one("| a | b |\n|---|:-:|\n| 1 | 2 |"), "a · b|1 · 2");
        // While it is still being written.
        assert_eq!(one("Text\n```sh\nls"), "Text|ls");
        assert_eq!(one("half **bo"), "half bo");
        assert!(blocks("\n\n```\n```").is_empty());
    }
    #[test]
    fn sound_in_a_file() {
        let v = wav(&[1, -1], 16000);
        assert_eq!((v.len(), &v[..4], &v[8..16], &v[44..]), (48, &b"RIFF"[..], &b"WAVEfmt "[..], &[1, 0, 255, 255][..]));
        assert_eq!(u32::from_le_bytes(v[4..8].try_into().unwrap()), 40);
        assert_eq!(["", "f", "fo", "foo", "foob"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg=="]);
        assert!(dictation(b"foo").contains("\"data\":\"Zm9v\""));
        assert_eq!((words(" Hi. \n"), words("[silence]\n"), words(" ")), (Some("Hi.".into()), None, None));
    }
    #[test]
    fn the_end_of_a_sentence_is_heard() {
        // One value for every tenth of a second; how long until it is over, and how.
        let run = |v: &[(f32, usize)]| {
            let mut e = Ear::default();
            let mut n = 0;
            for l in v.iter().flat_map(|(l, n)| std::iter::repeat_n(*l, *n)) {
                n += 1;
                match e.hear(l, 0.1) {
                    Heard::More => {}
                    end => return (end, n),
                }
            }
            (Heard::More, n)
        };
        for noise in [0.0, 0.001, 0.01] {
            let (end, n) = run(&[(noise, 10), (0.1, 20), (noise, 8), (0.1, 10), (noise, 60)]);
            assert_eq!(end, Heard::Done);
            assert!((63..=66).contains(&n), "a pause is not the end: {n}");
            assert_eq!(run(&[(noise, 200)]).0, Heard::Nothing);
        }
        // Speaking at once, without any silence before it.
        assert_eq!(run(&[(0.1, 30), (0.002, 30)]).0, Heard::Done);
        let long: Vec<_> = std::iter::repeat_n([(0.1, 9), (0.004, 1)], 200).flatten().collect();
        let (end, n) = run(&long);
        assert!(end == Heard::Done && (899..=902).contains(&n), "{n}");
        assert_eq!(run(&[(0.001, 10), (0.3, 1), (0.001, 100)]).0, Heard::Nothing, "a click is not a word");
    }
}
