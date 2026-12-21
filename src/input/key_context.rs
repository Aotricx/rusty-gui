//! Key contexts and the context predicate language used to scope key bindings.
//!
//! A [`KeyContext`] describes one node of the focus path, for example `"Editor mode=full"`.
//! A [`ContextPredicate`] selects contexts: `Editor`, `mode == full`, `mode != full`, `!readonly`,
//! `a && b`, `a || b`, parentheses, and the descendant operator `Workspace > Editor`.
//!
//! Operator precedence, loosest to tightest: `||`, `&&`, `==` / `!=`, `>`, `!`.

use crate::error::KeyBindingError;

/// Operating system family used for `os=...` context defaults and shortcut formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// Apple macOS.
    MacOs,
    /// Linux and other Unix-like systems.
    Linux,
    /// Microsoft Windows.
    Windows,
}

impl Os {
    /// The OS this binary was compiled for.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Value used for the `os` key in contexts (`macos`, `linux`, `windows`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Linux => "linux",
            Self::Windows => "windows",
        }
    }
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

/// Ordered set of identifiers and `key=value` pairs describing one focus-path node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyContext {
    entries: Vec<(String, Option<String>)>,
}

impl KeyContext {
    /// Creates an empty context.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a whitespace-separated list of `identifier` and `key=value` entries.
    ///
    /// # Errors
    /// Returns [`KeyBindingError::InvalidContext`] for empty keys/values or illegal characters.
    pub fn parse(input: &str) -> Result<Self, KeyBindingError> {
        let fail = |reason: &str| KeyBindingError::InvalidContext {
            input: input.to_owned(),
            reason: reason.to_owned(),
        };
        let mut context = Self::new();
        for token in input.split_whitespace() {
            match token.split_once('=') {
                Some((key, value)) => {
                    if key.is_empty() || value.is_empty() {
                        return Err(fail("key=value needs a non-empty key and value"));
                    }
                    if !key.chars().all(is_ident) || !value.chars().all(is_ident) {
                        return Err(fail("illegal character in key=value"));
                    }
                    context.set(key, value);
                }
                None => {
                    if !token.chars().all(is_ident) {
                        return Err(fail("illegal character in identifier"));
                    }
                    context.add(token);
                }
            }
        }
        Ok(context)
    }

    /// Adds an identifier (no-op when already present).
    pub fn add(&mut self, identifier: &str) {
        if !self.contains(identifier) {
            self.entries.push((identifier.to_owned(), None));
        }
    }

    /// Sets `key=value`, replacing an existing value for `key`.
    pub fn set(&mut self, key: &str, value: &str) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = Some(value.to_owned()),
            None => self.entries.push((key.to_owned(), Some(value.to_owned()))),
        }
    }

    /// Whether `key` is present, either as an identifier or as a `key=value` key.
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    /// Value of `key=value`, if set.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_deref())
    }

    /// Whether the context has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns a copy that also carries `os=<name>` unless an `os` entry already exists.
    #[must_use]
    pub fn with_os(&self, os: Os) -> Self {
        let mut copy = self.clone();
        if copy.get("os").is_none() {
            copy.set("os", os.name());
        }
        copy
    }
}

/// Parsed context predicate: `Editor`, `mode == full`, `mode != full`, `!readonly`, `a && b`,
/// `a || b`, parentheses, and the descendant operator `Workspace > Editor` (precedence, loosest
/// to tightest: `||`, `&&`, `==` / `!=`, `>`, `!`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextPredicate {
    /// The context contains the identifier or key.
    Identifier(String),
    /// `key == value`.
    Equal(String, String),
    /// `key != value` (also true when `key` is absent).
    NotEqual(String, String),
    /// `!predicate`.
    Not(Box<ContextPredicate>),
    /// `a && b`.
    And(Box<ContextPredicate>, Box<ContextPredicate>),
    /// `a || b`.
    Or(Box<ContextPredicate>, Box<ContextPredicate>),
    /// `ancestor > descendant`: the right side matches the deepest context and the left side
    /// matches some context above it.
    Descendant(Box<ContextPredicate>, Box<ContextPredicate>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    Not,
    And,
    Or,
    Eq,
    Ne,
    Gt,
    Open,
    Close,
}

/// Deepest nesting, and most tokens, a predicate may have. Keymaps are loaded from files, and
/// parsing, evaluating and dropping a predicate all recurse over its tree.
const MAX_DEPTH: usize = 64;
const MAX_TOKENS: usize = 256;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn expr(&mut self, min_bp: u8) -> Result<ContextPredicate, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("predicate is nested too deeply".into());
        }
        let mut left = self.prefix()?;
        loop {
            let (bp, token) = match self.peek() {
                Some(Token::Or) => (1, Token::Or),
                Some(Token::And) => (2, Token::And),
                Some(Token::Eq) => (3, Token::Eq),
                Some(Token::Ne) => (3, Token::Ne),
                Some(Token::Gt) => (4, Token::Gt),
                _ => break,
            };
            if bp < min_bp {
                break;
            }
            self.pos += 1;
            left = match token {
                Token::Eq | Token::Ne => {
                    let ContextPredicate::Identifier(key) = left else {
                        return Err("left side of ==/!= must be a plain identifier".into());
                    };
                    let Some(Token::Ident(value)) = self.peek().cloned() else {
                        return Err("expected a value after ==/!=".into());
                    };
                    self.pos += 1;
                    if token == Token::Eq {
                        ContextPredicate::Equal(key, value)
                    } else {
                        ContextPredicate::NotEqual(key, value)
                    }
                }
                Token::Or => ContextPredicate::Or(Box::new(left), Box::new(self.expr(bp + 1)?)),
                Token::And => ContextPredicate::And(Box::new(left), Box::new(self.expr(bp + 1)?)),
                _ => ContextPredicate::Descendant(Box::new(left), Box::new(self.expr(bp + 1)?)),
            };
        }
        self.depth -= 1;
        Ok(left)
    }

    fn prefix(&mut self) -> Result<ContextPredicate, String> {
        let token = self.peek().cloned();
        self.pos += 1;
        match token {
            Some(Token::Ident(name)) => Ok(ContextPredicate::Identifier(name)),
            Some(Token::Not) => Ok(ContextPredicate::Not(Box::new(self.expr(5)?))),
            Some(Token::Open) => {
                let inner = self.expr(0)?;
                if self.peek() == Some(&Token::Close) {
                    self.pos += 1;
                    Ok(inner)
                } else {
                    Err("missing closing parenthesis".into())
                }
            }
            Some(other) => Err(format!("unexpected token {other:?}")),
            None => Err("unexpected end of input".into()),
        }
    }
}

fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match (c, next) {
            (c, _) if c.is_whitespace() => i += 1,
            ('&', Some('&')) => {
                tokens.push(Token::And);
                i += 2;
            }
            ('|', Some('|')) => {
                tokens.push(Token::Or);
                i += 2;
            }
            ('=', Some('=')) => {
                tokens.push(Token::Eq);
                i += 2;
            }
            ('!', Some('=')) => {
                tokens.push(Token::Ne);
                i += 2;
            }
            ('!', _) => {
                tokens.push(Token::Not);
                i += 1;
            }
            ('>', _) => {
                tokens.push(Token::Gt);
                i += 1;
            }
            ('(', _) => {
                tokens.push(Token::Open);
                i += 1;
            }
            (')', _) => {
                tokens.push(Token::Close);
                i += 1;
            }
            (c, _) if is_ident(c) => {
                let start = i;
                while i < chars.len() && is_ident(chars[i]) {
                    i += 1;
                }
                tokens.push(Token::Ident(chars[start..i].iter().collect()));
            }
            (c, _) => return Err(format!("unexpected character {c:?}")),
        }
    }
    Ok(tokens)
}

impl ContextPredicate {
    /// Parses a predicate string.
    ///
    /// # Errors
    /// Returns [`KeyBindingError::InvalidPredicate`] describing the first problem found.
    pub fn parse(input: &str) -> Result<Self, KeyBindingError> {
        let fail = |reason: String| KeyBindingError::InvalidPredicate {
            input: input.to_owned(),
            reason,
        };
        let tokens = tokenize(input).map_err(fail)?;
        if tokens.len() > MAX_TOKENS {
            return Err(fail("predicate is too long".into()));
        }
        let mut parser = Parser {
            tokens,
            pos: 0,
            depth: 0,
        };
        let predicate = parser.expr(0).map_err(fail)?;
        if parser.pos != parser.tokens.len() {
            return Err(fail(format!(
                "unexpected trailing token {:?}",
                parser.tokens[parser.pos]
            )));
        }
        Ok(predicate)
    }

    /// Evaluates against a context stack (root first); the last entry is the deepest context.
    #[must_use]
    pub fn eval(&self, stack: &[KeyContext]) -> bool {
        let last = stack.last();
        match self {
            Self::Identifier(name) => last.is_some_and(|c| c.contains(name)),
            Self::Equal(key, value) => last.is_some_and(|c| c.get(key) == Some(value.as_str())),
            Self::NotEqual(key, value) => last.is_none_or(|c| c.get(key) != Some(value.as_str())),
            Self::Not(inner) => !inner.eval(stack),
            Self::And(a, b) => a.eval(stack) && b.eval(stack),
            Self::Or(a, b) => a.eval(stack) || b.eval(stack),
            Self::Descendant(ancestor, node) => {
                node.eval(stack) && (1..stack.len()).rev().any(|n| ancestor.eval(&stack[..n]))
            }
        }
    }

    /// Number of stack levels (1-based) at which this predicate first matches, searching from
    /// the deepest context outward. `None` when it never matches. Deeper means more specific.
    #[must_use]
    pub fn depth_of(&self, stack: &[KeyContext]) -> Option<usize> {
        (1..=stack.len()).rev().find(|&n| self.eval(&stack[..n]))
    }
}
