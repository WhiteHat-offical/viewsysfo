use clap::{Parser, ValueEnum};
use crossterm::{
    cursor, execute,
    terminal::{Clear, ClearType},
};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
use tabled::{
    builder::Builder,
    settings::{
        object::Columns,
        style::{Style, VerticalLine},
        Alignment, Modify,
    },
};

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum AlignArg {
    Left,
    Center,
    Right,
}

impl From<AlignArg> for Alignment {
    fn from(value: AlignArg) -> Self {
        match value {
            AlignArg::Left => Alignment::left(),
            AlignArg::Center => Alignment::center(),
            AlignArg::Right => Alignment::right(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
struct Config {
    interval: u64,
    align: AlignArg,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval: 1000,
            align: AlignArg::Center,
        }
    }
}

impl Config {
    fn apply_args(&mut self, args: &Args) {
        if let Some(interval) = args.interval {
            self.interval = interval;
        }
        if let Some(align) = args.align {
            self.align = align;
        }
    }
}

#[derive(Parser)]
struct Args {
    #[arg(short, long)]
    config: Option<PathBuf>,
    #[arg(short, long)]
    interval: Option<u64>,
    #[arg(short, long, value_enum)]
    align: Option<AlignArg>,
    #[arg(long)]
    once: bool,
    #[arg(long)]
    init_config: bool,
}

fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("USERPROFILE").map(|home| {
            PathBuf::from(home)
                .join(".configs")
                .join("viewsysfo")
                .join("config.toml")
        })
    }

    #[cfg(not(windows))]
    {
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("viewsysfo")
                .join("config.toml")
        })
    }
}

fn init_config_file(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if path.exists() {
        println!("Config already exists: {}", path.display());
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let content = toml::to_string_pretty(&Config::default())?;
    fs::write(path, content)?;
    println!("Created default config: {}", path.display());
    Ok(())
}

fn load_config(path: Option<&Path>) -> Config {
    match path.map(fs::read_to_string) {
        Some(Ok(raw)) => toml::from_str(&raw).unwrap_or_else(|err| {
            eprintln!("Error parsing config.toml: {}. Use default config.", err);
            Config::default()
        }),
        Some(Err(err)) if err.kind() == io::ErrorKind::NotFound => Config::default(),
        Some(Err(err)) => {
            eprintln!("Error reading config.toml: {}. Use default config.", err);
            Config::default()
        }
        None => Config::default(),
    }
}

fn build_table(
    free: f64,
    total: f64,
    used: f64,
    cpu_name: &str,
    cpu_cores: usize,
    cpu_freq: u64,
    alignment: Alignment,
) -> String {
    let mut builder = Builder::default();
    builder.push_record(["Free memory", &format!("{:.2} GB", free)]);
    builder.push_record(["Total memory", &format!("{:.2} GB", total)]);
    builder.push_record(["Used memory", &format!("{:.2} GB", used)]);
    builder.push_record(["CPU name", cpu_name]);
    builder.push_record(["CPU cores", &format!("{}", cpu_cores)]);
    builder.push_record([
        "CPU frequency",
        &format!("{} MHz {} GHz", cpu_freq, cpu_freq as f64 / 1000.0),
    ]);

    let style = Style::modern()
        .remove_horizontal()
        .verticals([(1, VerticalLine::new('┆').top('┬').bottom('┴'))]);

    builder
        .build()
        .with(style)
        .with(Modify::new(Columns::new(1..2)).with(alignment))
        .to_string()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let path = args.config.clone().or_else(config_path);

    if args.init_config {
        let target = path.ok_or("Could not determine home directory for config")?;
        return init_config_file(&target);
    }

    let mut cfg = load_config(path.as_deref());
    cfg.apply_args(&args);

    execute!(io::stdout(), cursor::Hide)?;
    ctrlc::set_handler(|| {
        let _ = execute!(io::stdout(), cursor::Show);
        println!();
        std::process::exit(0);
    })?;
    println!();

    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_frequency())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    )?;
    sys.refresh_cpu_list(CpuRefreshKind::nothing());

    let cpu_name = sys
        .cpus()
        .first()
        .map(|cpu| cpu.brand().trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());

    let alignment: Alignment = cfg.align.into();
    let mut first_run = true;

    loop {
        sys.refresh_memory();
        sys.refresh_cpu_frequency();

        let free_memory = sys.free_memory() as f64 / 1_073_741_824.0;
        let total_memory = sys.total_memory() as f64 / 1_073_741_824.0;
        let used_memory = sys.used_memory() as f64 / 1_073_741_824.0;

        let cpus = sys.cpus();
        let cpu_cores = cpus.len();
        let avg_freq: u64 =
            cpus.iter().map(|cpu| cpu.frequency()).sum::<u64>() / cpus.len().max(1) as u64;

        let table = build_table(
            free_memory,
            total_memory,
            used_memory,
            &cpu_name,
            cpu_cores,
            avg_freq,
            alignment,
        );

        let lines: Vec<&str> = table.lines().collect();
        if !first_run {
            execute!(io::stdout(), cursor::MoveUp(lines.len() as u16))?;
        }
        first_run = false;

        for line in &lines {
            execute!(io::stdout(), Clear(ClearType::CurrentLine))?;
            println!("{}", line);
        }

        if args.once {
            break;
        }

        io::stdout().flush()?;
        thread::sleep(Duration::from_millis(cfg.interval));
    }

    execute!(io::stdout(), cursor::Show)?;
    Ok(())
}
