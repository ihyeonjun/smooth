//! What a notification says and shows, taken from its original text (XML).

/// The words in it, one entry for each piece of text that is not empty. `values` are the names and words
/// that Windows keeps beside the text, for the places where it only says `{name}`.
pub fn lines(xml: &str, values: &[(String, String)]) -> Vec<String> {
    texts(xml, values).into_iter().filter(|(_, source)| !source).map(|(t, _)| t).collect()
}
/// Where it comes from, if it says so apart from the message. Browsers put the address of the website there.
pub fn source(xml: &str, values: &[(String, String)]) -> Option<String> {
    let (t, _) = texts(xml, values).into_iter().find(|(_, source)| *source)?;
    Some(t.strip_prefix("www.").unwrap_or(&t).to_string())
}
/// If `s` (just after `<`) begins a comment, processing instruction, or CDATA section,
/// returns `Some(tail)` where `tail` is `Some(after_end)` when closed or `None` when unterminated.
fn skip_markup(s: &str) -> Option<Option<&str>> {
    let (body, end) = [("!--", "-->"), ("?", "?>"), ("![CDATA[", "]]>")].into_iter().find_map(|(start, end)| Some((s.strip_prefix(start)?, end)))?;
    Some(body.split_once(end).map(|(_, tail)| tail))
}
/// Each piece of text, and whether it is the source.
fn texts(xml: &str, values: &[(String, String)]) -> Vec<(String, bool)> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        // Comments, processing instructions and CDATA outside a text element
        // are not elements, even if they contain something that looks like one.
        if let Some(after) = skip_markup(rest) {
            let Some(tail) = after else { break };
            rest = tail;
            continue;
        }
        if rest.starts_with("/visual") {
            break;
        }
        let Some(tag) = rest.strip_prefix("text") else { continue };
        rest = tag;
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some((text, tail)) = text_content(after) else { break };
        rest = tail;
        let words = value(text.trim(), values).unwrap_or(text.trim());
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            let source = attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("attribution"));
            out.push((words.replace("\r\n", "\n"), source));
        }
    }
    out
}
/// What a piece of text says, and what follows it. In CDATA everything is meant as it stands, also what looks like a tag.
fn text_content(mut s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    loop {
        let (words, tag) = s.split_once('<')?;
        out.push_str(&plain(words));
        if let Some(tail) = tag.strip_prefix("/text") {
            return Some((out, tail));
        }
        s = if let Some(comment) = tag.strip_prefix("!--") {
            comment.split_once("-->")?.1
        } else if let Some(literal) = tag.strip_prefix("![CDATA[") {
            let (literal, tail) = literal.split_once("]]>")?;
            out.push_str(literal);
            tail
        } else {
            &tag[end_of_tag(tag)? + 1..]
        };
    }
}
/// What `{name}` stands for. A name without a value is no name, but something in braces.
fn value<'a>(words: &str, values: &'a [(String, String)]) -> Option<&'a str> {
    let name = words.strip_prefix('{')?.strip_suffix('}')?;
    values.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim())
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..end_of_tag(rest)?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

/// Whether it waits for an answer, as a call, an alarm and a reminder do. That takes its buttons.
pub fn asks(xml: &str) -> bool {
    head(xml).and_then(|t| attr(t, "scenario")).is_some_and(|s| ["alarm", "reminder", "incomingCall"].iter().any(|a| s.eq_ignore_ascii_case(a)))
}

/// A field a notification asks the user to fill in: free text or a list of choices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub id: String,
    pub hint: String,
    pub initial: String,
    /// Non-empty for `<input type="selection">`: `(id, label)` pairs.
    pub choices: Vec<(String, String)>,
}

/// What an interactive notification button does.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Open(String),
    Tell { args: String, background: bool },
    Dismiss,
}

/// A button offered by a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    /// The input this button submits, when `hint-inputId` is set.
    pub input: Option<String>,
    pub target: Target,
}

/// Interactive inputs and buttons parsed from `<actions>` in a toast payload.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actions {
    pub inputs: Vec<Input>,
    pub buttons: Vec<Action>,
}

impl Actions {
    pub fn is_empty(&self) -> bool {
        self.buttons.is_empty()
    }
    /// First text input (for inline replies), if any.
    pub fn text_input(&self) -> Option<&Input> {
        self.inputs.iter().find(|i| i.choices.is_empty())
    }
    /// Index of the button that submits the text input (or the first callback button).
    pub fn reply_button(&self) -> Option<usize> {
        let id = self.text_input().map(|i| i.id.as_str())?;
        self.buttons.iter().position(|b| b.input.as_deref() == Some(id)).or_else(|| self.buttons.iter().position(|b| matches!(b.target, Target::Tell { .. })))
    }
}

/// Parse `<actions>` from toast XML into inputs and buttons.
pub fn actions(xml: &str, values: &[(String, String)]) -> Actions {
    let Some(start) = xml.find("<actions") else {
        return Actions::default();
    };
    let rest = &xml[start + 8..];
    let Some(tag_end) = end_of_tag(rest) else {
        return Actions::default();
    };
    if rest[..tag_end].ends_with('/') {
        return Actions::default();
    }
    let body = &rest[tag_end + 1..];
    let body = body.split_once("</actions").map_or(body, |(b, _)| b);

    let resolve = |raw: String| -> String {
        let trimmed = raw.trim();
        value(trimmed, values).map_or(raw, str::to_string)
    };

    let mut out = Actions::default();
    let mut scan = body;
    while let Some(i) = scan.find('<') {
        scan = &scan[i + 1..];
        if let Some(after) = skip_markup(scan) {
            let Some(tail) = after else { break };
            scan = tail;
            continue;
        }
        let Some(end) = end_of_tag(scan) else { break };
        let (tag, after) = (&scan[..end], &scan[end + 1..]);
        scan = after;
        let self_closing = tag.ends_with('/');

        if let Some(rest_tag) = tag.strip_prefix("input").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
            if out.inputs.len() >= 5 {
                continue;
            }
            let Some(id) = attr(rest_tag, "id").filter(|s| !s.is_empty() && s.len() <= 128) else {
                continue;
            };
            if out.inputs.iter().any(|x| x.id == id) {
                continue;
            }
            let kind = attr(rest_tag, "type").unwrap_or_default().to_ascii_lowercase();
            let hint = attr(rest_tag, "placeHolderContent").or_else(|| attr(rest_tag, "title")).map(resolve).unwrap_or_default();
            let mut initial = attr(rest_tag, "defaultInput").map(resolve).unwrap_or_default();
            match kind.as_str() {
                "text" => {
                    out.inputs.push(Input { id, hint, initial, choices: vec![] });
                }
                "selection" if !self_closing => {
                    let Some((inner, tail)) = scan.split_once("</input") else { continue };
                    scan = tail.split_once('>').map_or("", |(_, t)| t);
                    let mut choices = vec![];
                    let mut s = inner;
                    while let Some(j) = s.find("<selection") {
                        s = &s[j + 10..];
                        let Some(se) = end_of_tag(s) else { break };
                        let stag = &s[..se];
                        s = &s[se + 1..];
                        if let (Some(cid), Some(content)) = (attr(stag, "id").filter(|v| !v.is_empty()), attr(stag, "content").map(resolve).filter(|v| !v.is_empty())) {
                            choices.push((cid, content));
                            if choices.len() >= 16 {
                                break;
                            }
                        }
                    }
                    if choices.is_empty() {
                        continue;
                    }
                    if !choices.iter().any(|(cid, _)| cid == &initial) {
                        initial = choices[0].0.clone();
                    }
                    out.inputs.push(Input { id, hint, initial, choices });
                }
                _ => {}
            }
        } else if let Some(rest_tag) = tag.strip_prefix("action").filter(|r| r.is_empty() || r.starts_with(char::is_whitespace)) {
            if out.buttons.len() >= 5 {
                continue;
            }
            if attr(rest_tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("contextMenu")) {
                continue;
            }
            let Some(args) = attr(rest_tag, "arguments").filter(|a| !a.is_empty() && a.len() <= 8192) else {
                continue;
            };
            let act_type = attr(rest_tag, "activationType").unwrap_or_default().to_ascii_lowercase();
            let target = match act_type.as_str() {
                "protocol" if is_link(&args) => Target::Open(args),
                "" | "foreground" => Target::Tell { args, background: false },
                "background" => Target::Tell { args, background: true },
                "system" if args.eq_ignore_ascii_case("dismiss") => Target::Dismiss,
                _ => continue,
            };
            let input = attr(rest_tag, "hint-inputId").filter(|s| !s.is_empty());
            if input.as_ref().is_some_and(|id| !out.inputs.iter().any(|i| i.id == *id) || !matches!(target, Target::Tell { .. })) {
                continue;
            }
            let raw_label = attr(rest_tag, "content").map(resolve).unwrap_or_default();
            let label = raw_label.trim().to_string();
            let label = match (&target, label.is_empty()) {
                (Target::Dismiss, true) => crate::i18n::tr("Dismiss").into(),
                (_, true) if input.is_some() => crate::i18n::tr("Send").into(),
                (_, true) => continue,
                _ => label,
            };
            out.buttons.push(Action { label, input, target });
        }
    }
    if !out.buttons.iter().any(|b| matches!(b.target, Target::Tell { .. })) {
        out.inputs.clear();
    }
    out
}
/// What the first tag says about all of it.
fn head(xml: &str) -> Option<&str> {
    let rest = &xml[xml.find("<toast")? + 6..];
    Some(&rest[..end_of_tag(rest)?]).filter(|t| t.starts_with(char::is_whitespace))
}

/// What a click on a notification does.
#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    /// It opens an address.
    Open(String),
    /// The program that sent it gets these words back, and only that one knows what they mean.
    Tell(String),
    /// It says nothing about clicks, but has this name, by which its program may know it.
    Named(String),
}
/// What a click on it does, if it says so.
pub fn click(xml: &str) -> Option<Click> {
    let tag = head(xml)?;
    let words = attr(tag, "launch").filter(|w| !w.is_empty())?;
    match attr(tag, "activationType").unwrap_or_default().to_ascii_lowercase().as_str() {
        "protocol" => is_link(&words).then_some(Click::Open(words)),
        "" | "foreground" | "background" => Some(Click::Tell(words)),
        _ => None,
    }
}
/// What a click on one with this name does. Programs made with Electron rarely write anything about clicks into a
/// notification: they remember which one leads where.
pub fn click_named(xml: &str, tag: &str) -> Option<Click> {
    // Mostly the first tag says nothing at all.
    let elsewhere = head(xml).is_some_and(|t| attr(t, "activationType").is_some());
    click(xml).or_else(|| (xml.contains("<toast") && !elsewhere && tag_words(tag).is_some()).then(|| Click::Named(tag.into())))
}
/// How a program made with Electron is told that the notification of this name was clicked. It takes the words apart at
/// these signs, so a name with one of them would not arrive whole.
pub fn tag_words(tag: &str) -> Option<String> {
    (!tag.is_empty() && !tag.contains(['&', '='])).then(|| format!("type=click&tag={tag}"))
}
/// The class that an app of a package names for such words, in the manifest of the package.
pub fn listener(manifest: &str, app: &str) -> Option<String> {
    let of = |s: &str, name| attr(&s[..end_of_tag(s)?], name);
    let own = manifest.split("<Application").skip(1).find(|a| of(a, "Id").is_some_and(|id| id == app))?;
    of(&own[own.find("ToastNotificationActivation")?..], "ToastActivatorCLSID")
}
/// An address for a sender that says it only in the group of its notifications: the desktop app of Claude keeps
/// those of one session together, and has an address for every session.
pub fn session(aumid: &str, group: &str) -> Option<String> {
    let id = group.strip_prefix("session-").filter(|_| aumid.starts_with("Claude_"))?;
    let rest = id.strip_prefix("local_")?;
    let fine = (1..=64).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    fine.then(|| format!("claude://code/continue?session={id}"))
}
/// `ms-settings:…` or `https://…`, but no file and nothing that starts a program by its path. A notification has no reason
/// either to look through folders of another computer, or to start a troubleshooter that runs what it is told.
fn is_link(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !["file", "shell", "search", "search-ms", "ms-msdt"].iter().any(|n| scheme.eq_ignore_ascii_case(n))
}

/// Those of one sender together, as places in the list, which has the newest first. Whoever sent something last comes first.
pub fn groups<K: PartialEq>(from: &[K]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = vec![];
    for (i, k) in from.iter().enumerate() {
        match out.iter_mut().find(|g| from[g[0]] == *k) {
            Some(g) => g.push(i),
            None => out.push(vec![i]),
        }
    }
    out
}

/// Who sent all these: the one with the most first, and three at the most.
pub fn callers(from: &[&str]) -> String {
    let mut all = groups(from);
    all.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let name = |g: &Vec<usize>| if g.len() > 1 { format!("{} {}", from[g[0]], g.len()) } else { from[g[0]].to_string() };
    all.iter().take(3).map(name).collect::<Vec<_>>().join(" · ")
}

/// What to write on the badge of an app: its number, or nothing for a sign that only wants to be noticed. `None`: no badge.
pub fn badge(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<badge")? + 6..];
    let v = attr(&rest[..end_of_tag(rest)?], "value")?;
    match v.trim().parse::<u32>() {
        Ok(0) => None,
        Ok(n) if n > 99 => Some("99+".into()),
        Ok(n) => Some(n.to_string()),
        // The others tell how the app is doing, such as `available` or `playing`.
        Err(_) => ["activity", "alarm", "alert", "attention", "error", "newMessage"].contains(&v.trim()).then(String::new),
    }
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
pub(crate) fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_are_not_visible_notification_text() {
        let xml = "<toast><visual><binding template=\"ToastGeneric\"><!-- <text>not visible</text> --><text>Real message</text><!-- </visual> --><text>Second line</text></binding></visual></toast>";
        assert_eq!(lines(xml, &[]), ["Real message", "Second line"]);
        let xml = "<toast><visual><binding><?data <text>not visible</text>?><!-- <text placement='attribution'>false source</text> --><text><![CDATA[Real <text>]]></text><text placement='attribution'>actual source</text></binding></visual></toast>";
        assert_eq!(lines(xml, &[]), ["Real <text>"]);
        assert_eq!(source(xml, &[]).as_deref(), Some("actual source"));
    }
    #[test]
    fn names_those_who_wrote_the_most() {
        assert_eq!(callers(&["Chat", "Mail", "Mail", "Shop", "News", "Mail"]), "Mail 3 · Chat · Shop");
        assert_eq!(callers(&[]), "");
    }
    #[test]
    fn puts_those_of_one_sender_together() {
        assert_eq!(groups(&["mail", "build", "mail", "build", "build", "clock"]), [vec![0, 2], vec![1, 3, 4], vec![5]]);
        assert!(groups::<&str>(&[]).is_empty());
    }
    #[test]
    fn knows_what_waits_for_an_answer() {
        for x in ["<toast scenario='alarm'>", r#"<toast launch="a>b" scenario="incomingCall"><visual/></toast>"#, "<toast scenario = 'Reminder'/>"] {
            assert!(asks(x), "{x}");
        }
        for x in ["", "<toast", "<toast>", "<toast scenario='default'>", "<toast scenario='urgent'>", "<toasts scenario='alarm'>", "<toast><text scenario='alarm'/></toast>"] {
            assert!(!asks(x), "{x}");
        }
    }
    #[test]
    fn badges() {
        for (xml, text) in [(r#"<badge value="7"/>"#, "7"), (r#"<?xml version="1.0"?><badge version='1' value='250' />"#, "99+"), (r#"<badge value="newMessage"/>"#, "")] {
            assert_eq!(badge(xml).as_deref(), Some(text));
        }
        for none in [r#"<badge value="0"/>"#, r#"<badge value="none"/>"#, r#"<badge value="available"/>"#, "<badge/>", "<badge", "", r#"<toast value="3"/>"#] {
            assert_eq!(badge(none), None, "{none}");
        }
    }
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml, &[]), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x, &[]).iter().all(|l| l == "&"), "{x}");
        }
    }
    /// As Chromium writes them.
    #[test]
    fn keeps_the_website_apart_from_the_message() {
        let of =
            |site: &str| format!(r#"<toast><visual><binding template="ToastGeneric"><text>Instagram</text><text>Yoo</text><text placement="Attribution">{site}</text></binding></visual></toast>"#);
        assert_eq!(lines(&of("www.instagram.com"), &[]), ["Instagram", "Yoo"]);
        assert_eq!(source(&of("www.instagram.com"), &[]).as_deref(), Some("instagram.com"));
        assert_eq!(source(&of("example.com:8080"), &[]).as_deref(), Some("example.com:8080"));
        assert_eq!(source(&of(""), &[]), None);
        // Other programs name a source this way too.
        let sms = "<text placement = 'Attribution'>Via SMS</text><text>a</text>";
        assert_eq!((lines(sms, &[]), source(sms, &[]).as_deref()), (vec!["a".to_string()], Some("Via SMS")));
        assert_eq!(lines(r#"<text hint-placement="attribution">a</text><text placement="">b</text>"#, &[]), ["a", "b"]);
        // What a website writes itself is no source.
        assert_eq!(source("<toast><visual><text>a</text><text>placement=\"attribution\"</text></visual></toast>", &[]), None);
    }
    #[test]
    fn literal_tags_do_not_end_a_notification() {
        let xml = "<visual><text>A &amp; <![CDATA[</text> &amp; </visual>]]> B</text><text>Next</text></visual><text>Action</text>";
        assert_eq!(lines(xml, &[]), ["A & </text> &amp; </visual> B", "Next"]);
        assert_eq!(lines("<text>One<!-- two --> three</text>", &[]), ["One three"]);
        assert_eq!(lines("<text>One <b>two</b></text><text>Next</text>", &[]), ["One two", "Next"]);
        assert!(lines("<text><![CDATA[unfinished</text>", &[]).is_empty());
    }
    #[test]
    fn puts_the_values_in() {
        let of = |words: &[&str]| words.iter().map(|w| format!("<text>{w}</text>")).collect::<String>();
        let values = [("title", "Ola & {body}"), ("body", " 1 &lt; 2\r\n3 "), ("none", "")].map(|(k, v)| (k.to_string(), v.to_string()));
        // They are not XML, and nothing in them is a name again.
        assert_eq!(lines(&of(&["{title}", " {body} ", "{none}"]), &values), ["Ola & {body}", "1 &lt; 2\n3"]);
        // Braces that somebody wrote stay.
        let own = ["{other}", "{Title}", "a {title}", "{}", "{", "}"];
        assert_eq!(lines(&of(&own), &values), own);
        assert_eq!(lines(&of(&["{title}"]), &[]), ["{title}"]);
        assert_eq!(source(r#"<text placement="attribution">{title}</text>"#, &values).as_deref(), Some("Ola & {body}"));
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
        assert_eq!(face(r#"<image alt="Ola > Jan" placement="appLogoOverride" src="C:\x.png"/>"#), f(r"C:\x.png", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let to = |l: &str| Some(Click::Open(l.to_string()));
        assert_eq!(click(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(click("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            r#"<toast activationType="protocol"/>"#,
            r#"<toast activationType="foreground" launch=""/>"#,
            r#"<toast activationType="system" launch="dismiss"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch="search-ms:query=a&amp;crumb=location:\\server\b"/>"#,
            r#"<toast activationType="protocol" launch="Search:query=a"/>"#,
            r#"<toast activationType="protocol" launch="ms-msdt:/id PCWDiagnostic"/>"#,
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(click(x), None, "{x}");
        }
        // Only the program itself knows what this means.
        let tell = |l: &str| Some(Click::Tell(l.to_string()));
        assert_eq!(click(r#"<toast launch="ms-settings:printers"/>"#), tell("ms-settings:printers"));
        assert_eq!(click(r#"<toast activationType="Foreground" launch="action=open&amp;chat=7"/>"#), tell("action=open&chat=7"));
    }
    #[test]
    fn a_name_will_do_when_nothing_is_said_about_clicks() {
        let named = |xml, tag| click_named(xml, tag);
        assert_eq!(named("<toast><visual/></toast>", "7c1e-4b"), Some(Click::Named("7c1e-4b".into())));
        assert_eq!(named(r#"<toast launch=""/>"#, "a"), Some(Click::Named("a".into())));
        assert_eq!(named(r#"<toast launch="chat=7"/>"#, "a"), Some(Click::Tell("chat=7".into())));
        for (xml, tag) in [("<toast/>", ""), ("<toast/>", "a&type=reply"), ("<toast/>", "a=b"), ("", "a"), (r#"<toast activationType="protocol" launch="calc.exe"/>"#, "a")] {
            assert_eq!(named(xml, tag), None, "{xml} {tag}");
        }
        assert_eq!(tag_words("n#https://a.b#07").as_deref(), Some("type=click&tag=n#https://a.b#07"));
    }
    #[test]
    fn finds_who_hears_a_click() {
        let m = r#"<Package><Applications><Application Id="Other" Executable="o.exe"><uap:VisualElements/></Application>
            <Application Id="App" Executable="a.exe"><Extensions><desktop:Extension Category="windows.toastNotificationActivation">
            <desktop:ToastNotificationActivation ToastActivatorCLSID="849d5497-0c74-4be8-a4e0-6f1b2a4f2c11"/></desktop:Extension></Extensions></Application></Applications></Package>"#;
        assert_eq!(listener(m, "App").as_deref(), Some("849d5497-0c74-4be8-a4e0-6f1b2a4f2c11"));
        assert_eq!(listener(m, "Third"), None);
        assert_eq!(listener("<Application Id=\"App\"/>", "App"), None);
        assert_eq!(listener("<Application Id=", "App"), None);
    }
    #[test]
    fn leads_to_the_session() {
        let app = "Claude_pzs8sxrjxfjjc!Claude";
        assert_eq!(session(app, "session-local_f2b0-1a").as_deref(), Some("claude://code/continue?session=local_f2b0-1a"));
        for g in ["", "session-", "session-local_", "session-other", "local_f2b0", "session-local_a&b=c", "session-local_a b", "session-local_ą"] {
            assert_eq!(session(app, g), None, "{g}");
        }
        assert_eq!(session(app, &format!("session-local_{}", "a".repeat(65))), None);
        assert_eq!(session("Other_app!App", "session-local_f2b0"), None);
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
    #[test]
    fn parses_inline_reply_and_buttons() {
        let xml = r#"<toast launch="open"><actions>
            <input id="reply" type="text" placeHolderContent="Write a reply"/>
            <input id="snooze" type="selection" defaultInput="10">
                <selection id="5" content="5 min"/>
                <selection id="10" content="10 min"/>
            </input>
            <action content="Ignore" placement="contextMenu" arguments="ctx"/>
            <action content="" hint-inputId="reply" activationType="background" arguments="action=reply"/>
            <action content="Open" activationType="protocol" arguments="https://example.com"/>
            <action content="Bad" activationType="protocol" arguments="file:///C:/Windows/calc.exe"/>
            <action content="Dismiss" activationType="system" arguments="dismiss"/>
        </actions></toast>"#;
        let a = actions(xml, &[]);
        assert_eq!(a.inputs.len(), 2);
        assert_eq!(a.inputs[0].hint, "Write a reply");
        assert_eq!(a.inputs[1].initial, "10");
        assert_eq!(a.inputs[1].choices.len(), 2);
        assert_eq!(a.buttons.len(), 3);
        assert_eq!(a.buttons[0].input.as_deref(), Some("reply"));
        assert_eq!(a.buttons[0].target, Target::Tell { args: "action=reply".into(), background: true });
        assert_eq!(a.buttons[1].target, Target::Open("https://example.com".into()));
        assert_eq!(a.buttons[2].target, Target::Dismiss);
        assert_eq!(a.reply_button(), Some(0));
    }
}
