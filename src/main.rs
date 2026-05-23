use clap::Parser;
use f2::cli::Cli;
use f2::eval::eval_file;
use f2::parser::parse;
use f2::repl::Repl;
use f2::types;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    if cli.check {
        let Some(path) = cli.file else {
            anyhow::bail!("--check requires a file path");
        };
        let source = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("failed to read {}: {}", path.display(), e))?;
        let program = parse(&source)?;
        match types::check(&program) {
            Ok(ty) => {
                println!("{}", types::pretty_type(&ty));
                Ok(())
            }
            Err(e) => Err(anyhow::anyhow!("type error: {}", e)),
        }
    } else if let Some(path) = cli.file {
        eval_file(path)?;
        Ok(())
    } else {
        let mut repl: Repl = cli.repl.try_into()?;
        repl.run()?;
        Ok(())
    }
}
