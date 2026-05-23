use crate::interpreter::{Env, Scope, eval_program};
use crate::parser::parse;
use crate::types::Inferer;
use anyhow::Context;
use rustyline::error::ReadlineError;
use rustyline::history::FileHistory;
use rustyline::validate::{ValidationContext, ValidationResult, Validator};
use rustyline::{Completer, Editor, Helper, Highlighter, Hinter};
use serde_json::to_string;

#[derive(Completer, Helper, Highlighter, Hinter)]
struct REPLHelper {}

impl Validator for REPLHelper {
    fn validate(&self, ctx: &mut ValidationContext) -> rustyline::Result<ValidationResult> {
        let input = ctx.input();

        if input.is_empty() {
            return Ok(ValidationResult::Valid(None));
        }

        // If the input ends with a newline, it means the user pressed Enter on an empty line
        // at the end of a multi-line input, which we treat as a submission/abort.
        if input.ends_with('\n') {
            return Ok(ValidationResult::Valid(None));
        }

        match parse(input) {
            Ok(_) => {
                if ends_with_continuation_comma(input) {
                    Ok(ValidationResult::Incomplete)
                } else {
                    Ok(ValidationResult::Valid(None))
                }
            }
            Err(_) => {
                // Treat parse errors as incomplete to allow for multi-line input.
                Ok(ValidationResult::Incomplete)
            }
        }
    }
}

/// `%show EXPR` / `%s EXPR`. Parses the rest of the line as a program and
/// infers its type against the REPL's persistent type env, then rolls back
/// any bindings the query introduced so `%t f = ...` doesn't bind `f`.
fn show_type(src: &str, inf: &mut Inferer) -> anyhow::Result<String> {
    let program = parse(src).map_err(|e| anyhow::anyhow!("parse error: {}", e))?;
    let mark = inf.mark();
    let result = inf.infer_program(&program);
    inf.restore(mark);
    let ty = result.map_err(|e| anyhow::anyhow!("type error: {}", e))?;
    Ok(crate::types::pretty_type(&ty))
}

// Scan past whitespace, newlines, comments, and string literals to find the
// last syntactically meaningful character. Strings have no escape sequences
// in this grammar, so `"..."` matching is sufficient.
fn ends_with_continuation_comma(s: &str) -> bool {
    let mut last: Option<char> = None;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => {
                while let Some(&n) = chars.peek() {
                    if n == '\n' || n == '\r' {
                        break;
                    }
                    chars.next();
                }
            }
            '"' => {
                last = Some('"');
                for c2 in chars.by_ref() {
                    if c2 == '"' {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {}
            c => last = Some(c),
        }
    }
    last == Some(',')
}

use crate::cli::ReplConfig;

pub struct Repl {
    cfg: ReplConfig,
    rl: Editor<REPLHelper, FileHistory>,
    env: Env,
    inferer: Inferer,
}

impl Repl {
    pub fn new() -> Self {
        let cfg: ReplConfig = Default::default();
        Self::with_config(cfg).unwrap()
    }
    pub fn with_config(cfg: ReplConfig) -> anyhow::Result<Self> {
        let rlcfg = rustyline::Config::builder()
            .edit_mode(cfg.edit_mode.into())
            .color_mode(cfg.color_mode.into())
            .build();
        let helper = REPLHelper {};
        let mut rl = Editor::with_config(rlcfg)?;
        rl.set_helper(Some(helper));

        // Try to load history from a local file. A missing file is not an error —
        // it just means there's no prior history to restore.
        match rl.load_history(&cfg.history_path) {
            Ok(()) => {}
            Err(ReadlineError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }

        let env = Scope::new();
        crate::prelude::install(&env);

        // Persistent type-checker env, parallel to the runtime env. Built
        // once with the prelude schemes; assignments grow it across lines.
        let inferer = Inferer::new();
        Ok(Self {
            cfg,
            rl,
            env,
            inferer,
        })
    }

    pub fn run(&mut self) -> anyhow::Result<()> {
        println!("ff self — Ctrl-D to exit, blank line to submit/abort multi-line input");
        loop {
            let prompt = ">> ";
            let readline = self.rl.readline(prompt);
            match readline {
                Ok(line) => {
                    if line.trim().is_empty() {
                        continue;
                    }

                    self.rl.add_history_entry(line.as_str()).ok();
                    self.handle_command(Command::from_str(&line));
                }
                Err(ReadlineError::Interrupted) => {
                    // Ctrl-C: Clear the current buffer and start over
                    continue;
                }
                Err(ReadlineError::Eof) => {
                    break Ok(());
                }

                Err(e) => {
                    eprintln!("error: {}", e);
                    Err(e)?;
                }
            }
        }
    }

    fn save_history(&mut self) -> anyhow::Result<()> {
        if self.cfg.should_write_history {
            self.rl.save_history(&self.cfg.history_path)?;
        }

        Ok(())
    }

    fn handle_command(&mut self, command: Command) {
        match self.execute_command(command) {
            Ok(output) => {
                println!("{}", output);
                let _ = self.save_history();
            }
            Err(e) => eprintln!("{}", e),
        }
    }

    /// Executes the command logic, returning the string to be printed on success.
    fn execute_command(&mut self, command: Command) -> anyhow::Result<String> {
        match command {
            Command::Show { var } => show_type(var, &mut self.inferer),
            Command::Repeat => {
                let line = self
                    .rl
                    .history()
                    .iter()
                    .rev()
                    .skip_while(|c| c.starts_with("#"))
                    .take(1)
                    .next()
                    .ok_or(anyhow::anyhow!("nothing to repeat"))
                    .cloned();

                line.and_then(|line| {
                    self.execute_command(Command::Program {
                        line: line.as_str(),
                    })
                })
            }

            Command::Program { line } => {
                let program = parse(line).context("parse error")?;

                let mark = self.inferer.mark();

                // Run inference; rollback and bail if it fails
                if let Err(e) = self.inferer.infer_program(&program) {
                    self.inferer.restore(mark);
                    return Err(anyhow::anyhow!("type error: {}", e));
                }
                let v = eval_program(&program, &self.env)
                    .map_err(|e| anyhow::anyhow!("error: {}", e))?;

                Ok(v.to_string())
            }
        }
    }
}

impl Default for Repl {
    fn default() -> Self {
        Self::new()
    }
}

impl TryFrom<ReplConfig> for Repl {
    type Error = anyhow::Error;
    fn try_from(value: ReplConfig) -> Result<Self, Self::Error> {
        Self::with_config(value)
    }
}

enum Command<'a> {
    Show { var: &'a str },
    Repeat,
    Program { line: &'a str },
}

impl<'a> Command<'a> {
    fn from_str(s: &'a str) -> Self {
        let trimmed = s.trim_start();
        if trimmed.starts_with("#repeat") || trimmed.starts_with("#.") {
            return Command::Repeat;
        }
        if let Some(var) = trimmed
            .strip_prefix("#show ")
            .or_else(|| trimmed.strip_prefix("#s "))
        {
            return Command::Show { var };
        }

        Command::Program { line: s }
    }
}
