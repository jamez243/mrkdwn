//! Simple code colouring. It knows comments, strings, numbers, keywords and
//! names before a bracket, which covers most languages without a parser each.
use crate::look::Class;
use std::ops::Range;

#[cfg(test)]
const LANGUAGES: &[&str] = &[
    "bash", "c", "cpp", "csharp", "css", "diff", "dockerfile", "go", "html", "java", "javascript", "json",
    "kotlin", "lua", "markdown", "mermaid", "php", "powershell", "python", "ruby", "rust", "sql", "swift",
    "toml", "typescript", "xml", "yaml",
];

const WORDS: &str = "abstract and as async await begin bool boolean break case catch char class const constexpr \
continue crate def default defer del delete do done double dyn echo elif else elsif end enum esac except export \
extends extern false fi final finally float fn for foreach from func function global go goto if impl implements \
import in include instanceof int interface internal is lambda let local long loop match mod module move mut \
namespace new nil none None not null or override package param pass private protected pub public raise readonly \
ref require return self Self short signed sizeof static string struct super switch template then this throw throws \
trait true True False try type typedef typeof undefined union unless unsafe unsigned until use using val var \
virtual void when where while with yield";

const SQL: &str = "add all alter and as asc between by case count create delete desc distinct drop else end exists \
from full group having in index inner insert into is join key left like limit not null on or order outer primary \
right select set sum table then union unique update values view when where with";

struct Rules {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    words: &'static str,
    quotes: &'static str,
}

fn rules(language: &str) -> Option<Rules> {
    let c = Some(("/*", "*/"));
    let (line, block, words, quotes): (&[&str], _, _, _) = match language {
        "" | "text" | "txt" | "plain" | "plaintext" | "markdown" | "md" | "mermaid" => return None,
        "python" | "py" | "ruby" | "rb" | "bash" | "sh" | "shell" | "zsh" | "yaml" | "yml" | "toml" | "ini"
        | "dockerfile" | "makefile" | "r" | "perl" | "elixir" => (&["#"], None, WORDS, "\"'"),
        "powershell" | "ps1" => (&["#"], Some(("<#", "#>")), WORDS, "\"'"),
        "sql" => (&["--"], c, SQL, "'\""),
        "lua" => (&["--"], Some(("--[[", "]]")), WORDS, "\"'"),
        "haskell" | "hs" => (&["--"], Some(("{-", "-}")), WORDS, "\""),
        "html" | "xml" | "svg" | "vue" => (&[], Some(("<!--", "-->")), "", "\"'"),
        "css" => (&[], c, "", "\"'"),
        "rust" | "rs" => (&["//"], c, WORDS, "\""),
        _ => (&["//"], c, WORDS, "\"'`"),
    };
    Some(Rules { line, block, words, quotes })
}

pub fn colour(code: &str, language: &str) -> Vec<(Range<usize>, Class)> {
    let language = language.to_lowercase();
    if language == "diff" {
        return diff(code);
    }
    let Some(rules) = rules(&language) else { return vec![] };
    let ignore_case = language == "sql";
    let bytes = code.as_bytes();
    let mut out = vec![];
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        if let Some((open, close)) = rules.block
            && rest.starts_with(open)
        {
            let len = rest[open.len()..].find(close).map_or(rest.len(), |n| open.len() + n + close.len());
            out.push((at..at + len, Class::Comment));
            at += len;
            continue;
        }
        let at_word = at == 0 || !is_word(bytes[at - 1]);
        if rules.line.iter().any(|l| rest.starts_with(l) && (*l != "#" || at_word && bytes.get(at.wrapping_sub(1)) != Some(&b'$'))) {
            let len = rest.find('\n').unwrap_or(rest.len());
            out.push((at..at + len, Class::Comment));
            at += len;
            continue;
        }
        let c = rest.chars().next().unwrap();
        if rules.quotes.contains(c) && (c != '\'' || at_word) {
            let mut end = rest.len();
            let mut skip = false;
            for (i, d) in rest.char_indices().skip(1) {
                if skip {
                    skip = false;
                } else if d == '\\' {
                    skip = true;
                } else if d == c {
                    end = i + 1;
                    break;
                } else if d == '\n' && c != '`' {
                    end = i;
                    break;
                }
            }
            out.push((at..at + end, Class::Text));
            at += end;
            continue;
        }
        if c.is_ascii_digit() && at_word {
            let len = rest.bytes().take_while(|b| is_word(*b) || *b == b'.').count();
            out.push((at..at + len, Class::Number));
            at += len;
            continue;
        }
        if c.is_ascii() && is_word(c as u8) {
            let len = rest.bytes().take_while(|b| is_word(*b)).count();
            let word = &rest[..len];
            let low = word.to_ascii_lowercase();
            let key = if ignore_case { low.as_str() } else { word };
            if rules.words.split_whitespace().any(|w| w == key) {
                out.push((at..at + len, Class::Keyword));
            } else if bytes.get(at + len) == Some(&b'(') || (rules.words.is_empty() && at > 0 && b"</".contains(&bytes[at - 1])) {
                out.push((at..at + len, Class::Name));
            }
            at += len;
            continue;
        }
        at += c.len_utf8();
    }
    out
}

fn diff(code: &str) -> Vec<(Range<usize>, Class)> {
    let mut at = 0;
    let mut out = vec![];
    for line in code.split('\n') {
        let class = match line.as_bytes().first() {
            Some(b'+') => Some(Class::Text),
            Some(b'-') => Some(Class::Number),
            Some(b'@') => Some(Class::Keyword),
            _ => None,
        };
        out.extend(class.map(|c| (at..at + line.len(), c)));
        at += line.len() + 1;
    }
    out
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_rust() {
        let code = "let a = \"x\"; // hi\nf(12)";
        let got: Vec<_> = colour(code, "rust").into_iter().map(|(r, c)| (&code[r], c)).collect();
        assert_eq!(
            got,
            [("let", Class::Keyword), ("\"x\"", Class::Text), ("// hi", Class::Comment), ("f", Class::Name), ("12", Class::Number)]
        );
        for language in LANGUAGES {
            colour("é \"unclosed\n 'a /* 🙂", language);
        }
    }
}
