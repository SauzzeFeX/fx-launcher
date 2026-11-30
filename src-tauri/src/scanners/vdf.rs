//! Minimal parser for Valve's KeyValues text format (`libraryfolders.vdf`,
//! `appmanifest_*.acf`). Keys are matched case-insensitively.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(BTreeMap<String, Vdf>),
}

impl Vdf {
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(m) => m.get(&key.to_ascii_lowercase()),
            Vdf::Str(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s.as_str()),
            Vdf::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &Vdf)> {
        let map = match self {
            Vdf::Obj(m) => Some(m),
            Vdf::Str(_) => None,
        };
        map.into_iter().flat_map(|m| m.iter())
    }
}

enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokenize(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        '"' => break,
                        _ => s.push(c),
                    }
                }
                out.push(Tok::Str(s));
            }
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                // Unquoted token (rare in Steam files).
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '{' || n == '}' || n == '"' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                out.push(Tok::Str(s));
            }
        }
    }
    out
}

fn parse_obj(toks: &[Tok], pos: &mut usize) -> BTreeMap<String, Vdf> {
    let mut map = BTreeMap::new();
    while *pos < toks.len() {
        match &toks[*pos] {
            Tok::Close => {
                *pos += 1;
                break;
            }
            Tok::Open => {
                // Stray brace; skip it.
                *pos += 1;
            }
            Tok::Str(key) => {
                let key = key.to_ascii_lowercase();
                *pos += 1;
                match toks.get(*pos) {
                    Some(Tok::Str(v)) => {
                        map.insert(key, Vdf::Str(v.clone()));
                        *pos += 1;
                    }
                    Some(Tok::Open) => {
                        *pos += 1;
                        map.insert(key, Vdf::Obj(parse_obj(toks, pos)));
                    }
                    _ => break,
                }
            }
        }
    }
    map
}

/// Parses a VDF document. Malformed input yields as much as could be read.
pub fn parse(src: &str) -> Vdf {
    let toks = tokenize(src);
    let mut pos = 0;
    Vdf::Obj(parse_obj(&toks, &mut pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders() {
        let src = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps" { "228980" "1" "570" "2" }
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        let v = parse(src);
        let lf = v.get("libraryfolders").unwrap();
        let paths: Vec<_> = lf.entries().filter_map(|(_, e)| e.str("path")).collect();
        assert_eq!(paths, vec!["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]);
    }

    #[test]
    fn parses_appmanifest_case_insensitively() {
        let src = "\"AppState\"\n{\n\t\"appid\"\t\t\"570\"\n\t\"name\"\t\t\"Dota 2\"\n\t\"installdir\"\t\t\"dota 2 beta\"\n}";
        let v = parse(src);
        let s = v.get("appstate").unwrap();
        assert_eq!(s.str("AppID"), Some("570"));
        assert_eq!(s.str("name"), Some("Dota 2"));
        assert_eq!(s.str("installdir"), Some("dota 2 beta"));
    }

    #[test]
    fn tolerates_truncated_input() {
        let v = parse("\"a\" { \"b\" \"c\" ");
        assert_eq!(v.get("a").unwrap().str("b"), Some("c"));
    }
}
