//! Subtitles in SubRip (`.srt`) form: numbered cues, each a time range and
//! one or more lines of text. Tags such as `<i>` are dropped.

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

fn time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let mut parts = s.split(':');
    let (h, m, sec) = (parts.next()?, parts.next()?, parts.next()?);
    Some(h.trim().parse::<f64>().ok()? * 3600.0 + m.parse::<f64>().ok()? * 60.0 + sec.parse::<f64>().ok()?)
}

fn untag(line: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in line.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

/// The cues of `text` in time order; blocks without a valid time are skipped.
pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
        if lines.peek().is_some_and(|l| !l.contains("-->")) {
            lines.next();
        }
        let Some((from, to)) = lines.next().and_then(|l| l.split_once("-->")) else { continue };
        let (Some(start), Some(end)) = (time(from), time(to.split_whitespace().next().unwrap_or(""))) else { continue };
        let words: Vec<String> = lines.map(untag).filter(|l| !l.is_empty()).collect();
        if !words.is_empty() {
            cues.push(Cue { start, end: end.max(start), text: words.join(" ") });
        }
    }
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

/// The cue being spoken at `sec`, or the last one before it.
pub fn at(cues: &[Cue], sec: f64) -> Option<usize> {
    cues.partition_point(|c| c.start <= sec).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cues() {
        let text = "\u{feff}1\r\n00:00:00,000 --> 00:00:03,120\r\nThis is a download\r\nfrom <i>BBC</i>.\r\n\r\n2\n00:01:13,380 --> 00:01:15,940\nHello, I'm Rob.\n\n3\nbroken\n\n";
        let cues = parse(text);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "This is a download from BBC.");
        assert!((cues[1].start - 73.38).abs() < 1e-9 && (cues[1].end - 75.94).abs() < 1e-9);
        assert_eq!(at(&cues, 0.0), Some(0));
        assert_eq!(at(&cues, 50.0), Some(0));
        assert_eq!(at(&cues, 74.0), Some(1));
        assert_eq!(at(&[], 3.0), None);
    }
}
