//! A small reader for Valve's text "KeyValues" format (VDF/ACF), used by
//! Steam's `libraryfolders.vdf`, `appmanifest_*.acf` and `loginusers.vdf`:
//!
//! ```text
//! "AppState"
//! {
//!     "appid"     "730"
//!     "name"      "Counter-Strike 2"
//! }
//! ```
//!
//! Keys are looked up ignoring case (Steam isn't consistent about it).
//! Comments (`//`), unquoted tokens and `[$WIN32]`-style conditions are handled;
//! a damaged file gives as much as could be read rather than nothing.

#[derive(Clone, Debug, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// A child by key (case-insensitive).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    /// A text value by key.
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s.as_str()),
            Vdf::Obj(_) => None,
        }
    }

    /// A number by key.
    pub fn num(&self, key: &str) -> Option<i64> {
        self.str(key)?.trim().parse().ok()
    }

    /// The key/value pairs of an object (empty for text).
    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(items) => items,
            Vdf::Str(_) => &[],
        }
    }
}

/// Parses a whole file. The result is an object holding the top-level keys.
pub fn parse(text: &str) -> Vdf {
    let tokens = tokenize(text.trim_start_matches('\u{feff}'));
    let mut pos = 0;
    Vdf::Obj(parse_object(&tokens, &mut pos))
}

#[derive(Debug, PartialEq)]
enum Tok {
    Text(String),
    Open,
    Close,
}

fn parse_object(tokens: &[Tok], pos: &mut usize) -> Vec<(String, Vdf)> {
    let mut items = Vec::new();
    while *pos < tokens.len() {
        match &tokens[*pos] {
            Tok::Close => {
                *pos += 1;
                break;
            }
            Tok::Open => {
                // A stray brace: read and drop what's inside.
                *pos += 1;
                parse_object(tokens, pos);
            }
            Tok::Text(key) => {
                *pos += 1;
                match tokens.get(*pos) {
                    Some(Tok::Text(value)) => {
                        *pos += 1;
                        items.push((key.clone(), Vdf::Str(value.clone())));
                    }
                    Some(Tok::Open) => {
                        *pos += 1;
                        let child = parse_object(tokens, pos);
                        items.push((key.clone(), Vdf::Obj(child)));
                    }
                    Some(Tok::Close) | None => {}
                }
            }
        }
    }
    items
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '/' if chars.peek() == Some(&'/') => {
                // Comment to the end of the line.
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '[' => {
                // A platform condition like [$WIN32]: ignore it.
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        c => s.push(c),
                    }
                }
                out.push(Tok::Text(s));
            }
            c => {
                // An unquoted token.
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push(Tok::Text(s));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_folders() {
        let text = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps"
		{
			"730"		"71783308697"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"   // second drive
	}
}"#;
        let v = parse(text);
        let lf = v.get("LibraryFolders").unwrap();
        assert_eq!(lf.entries().len(), 2);
        assert_eq!(lf.get("0").unwrap().str("path"), Some("C:\\Program Files (x86)\\Steam"));
        assert_eq!(lf.get("1").unwrap().str("PATH"), Some("D:\\SteamLibrary"));
        assert_eq!(lf.get("0").unwrap().get("apps").unwrap().num("730"), Some(71783308697));
    }

    #[test]
    fn damaged_and_odd_files() {
        let v = parse("\"AppState\" { \"appid\" \"10\" \"name\" \"Quote \\\"x\\\"\" [$WIN32] unquoted 5 \"cut\" {");
        let a = v.get("appstate").unwrap();
        assert_eq!(a.num("appid"), Some(10));
        assert_eq!(a.str("name"), Some("Quote \"x\""));
        assert_eq!(a.num("unquoted"), Some(5));
        assert_eq!(parse(""), Vdf::Obj(vec![]));
    }
}
