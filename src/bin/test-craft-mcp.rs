use std::{io, path::PathBuf};
use test_craft::{
    mcp::{self, Config},
    paths::data_root,
};

fn run() -> Result<(), String> {
    let mut data = Some(data_root());
    let mut output = None;
    let mut print_config = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => {
                data = Some(PathBuf::from(
                    args.next()
                        .ok_or("Informe a pasta de dados após --data-dir.")?,
                ))
            }
            "--output-dir" => {
                output = Some(PathBuf::from(
                    args.next()
                        .ok_or("Informe a pasta de saída após --output-dir.")?,
                ))
            }
            "--demo" => data = None,
            "--print-config" => print_config = true,
            "--version" => {
                println!("test-craft-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!("Test Craft MCP {}\n\nServidor local stdio.\n  --data-dir PASTA    Mesma pasta data do aplicativo (somente leitura do banco)\n  --output-dir PASTA  Destino dos PDFs e gabaritos\n  --demo             Usar exemplos em memória\n  --print-config     Exibir configuração JSON para um cliente MCP e sair\n  --version          Exibir versão\n\nConsulte MCP.md para instruções e exemplos.",env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => return Err(format!("Argumento desconhecido: {arg}. Use --help.")),
        }
    }
    let current = std::env::current_dir().map_err(|e| e.to_string())?;
    if let Some(path) = &mut data {
        if path.is_relative() {
            *path = current.join(&*path);
        }
    }
    let mut output = output.unwrap_or_else(|| {
        data.as_ref()
            .map_or_else(|| current.join("provas-mcp"), |d| d.join("provas"))
    });
    if output.is_relative() {
        output = current.join(output);
    }
    if print_config {
        let config = mcp::client_config(
            &std::env::current_exe().map_err(|e| e.to_string())?,
            data.as_deref(),
            &output,
        );
        println!(
            "{}",
            serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    mcp::serve(
        Config {
            data_dir: data,
            output_dir: output,
        },
        io::stdin().lock(),
        io::stdout().lock(),
    )
    .map_err(|e| e.to_string())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("Test Craft MCP: {error}");
        std::process::exit(1);
    }
}
