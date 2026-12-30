//! The settings of the assistant, and its place on the bar.
use super::{Bar, Island};
use serde::{Deserialize, Serialize};

/// Its key is not in here: this file is one people show to others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gemini {
    /// Win+C, or the Copilot key, opens it.
    pub shortcut: bool,
    /// Empty for the one in `gemini::MODEL`.
    pub model: String,
    /// Read the answer aloud when the question was spoken.
    pub speak: bool,
    /// An answer that is read aloud to a question asked without the chat does not open it.
    pub only_heard: bool,
    /// It stays open next to other windows.
    pub stay: bool,
}
impl Default for Gemini {
    fn default() -> Self {
        Self { shortcut: true, model: String::new(), speak: true, only_heard: false, stay: true }
    }
}

impl Bar {
    /// Put the assistant on the bar, left of the pill, or take it off.
    pub fn show_gemini(&mut self, on: bool) {
        if !on {
            self.put(Island::Gemini, None);
        } else if self.zone(Island::Gemini).is_none() {
            // At the same end of the bar as the pill, or with it in the middle.
            let zone = self.zone(Island::Pill).unwrap_or_default();
            let before = self.row(zone).iter().take_while(|i| **i != Island::Pill).last().copied();
            self.move_to(Island::Gemini, zone, before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    #[test]
    fn the_assistant_stands_left_of_the_pill() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(!c.bar.order.contains(&Island::Gemini), "nobody gets it unasked");
        c.bar.show_gemini(true);
        c.bar.show_gemini(true);
        assert_eq!(c.bar.order, [Island::Status, Island::Gemini, Island::Pill, Island::Apps]);
        c.gemini.stay = false;
        c.gemini.only_heard = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        // Wherever it was dragged to is where it stays.
        c.bar.order.swap(1, 3);
        c.bar.show_gemini(true);
        assert_eq!(c.bar.order.last(), Some(&Island::Gemini));
        c.bar.show_gemini(false);
        assert!(!c.bar.order.contains(&Island::Gemini));
        // The bar has ends of its own, and it may stand there.
        c.bar.put(Island::Gemini, Some(Zone::Right));
        c.bar.show_gemini(true);
        assert_eq!(c.bar.islands().filter(|i| *i == Island::Gemini).count(), 1);
        c.bar.show_gemini(false);
        assert_eq!(c.bar.zone(Island::Gemini), None);
        c.bar.arrange(Layout::Windows);
        c.bar.show_gemini(true);
        let row = c.bar.row(c.bar.zone(Island::Pill).unwrap());
        let at = |i| row.iter().position(|x| *x == i).unwrap();
        assert_eq!(at(Island::Gemini) + 1, at(Island::Pill));
    }
}
