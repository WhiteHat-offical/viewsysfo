use clap::{Parser, ValueEnum};
use crossterm::{
    cursor, execute,
    terminal::{Clear, ClearType},
};
use std::io::{self, Write};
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
#[derive(Copy, Clone, PartialEq, Eq, ValueEnum)]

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
#[derive(Parser)]

struct Args {
    #[arg(short, long, default_value_t = 1000)]
    interval: u64,
    #[arg(short, long, value_enum, default_value_t = AlignArg::Center)]
    align: AlignArg,
    #[arg(long)]
    once: bool,
}
fn build_table(
    free: f64,
    total: f64,
    used: f64,
    cpu_name: &str,
    cpu_cores: usize,
    cpu_frenq: u64,
) -> String {
    let args = Args::parse();
    let alignment: Alignment = args.align.into();
    let mut builder = Builder::default();
    builder.push_record(["Free memory", &format!("{:.2} GB", free)]);
    builder.push_record(["Total memory", &format!("{:.2} GB", total)]);
    builder.push_record(["Used memory", &format!("{:.2} GB", used)]);
    builder.push_record(["CPU name", &cpu_name]);
    builder.push_record(["CPU cores", &format!("{}", cpu_cores)]);
    builder.push_record([
        "CPU frequency",
        &format!("{} MHz {} GHz", cpu_frenq, cpu_frenq as f64 / 1000.0),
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
    execute!(io::stdout(), cursor::Hide)?;
    ctrlc::set_handler(|| {
        let _ = execute!(io::stdout(), cursor::Show);
        println!();
        std::process::exit(0);
    })?;
    println!();
    let args = Args::parse();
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
    let mut first_run = true;
    loop {
        sys.refresh_memory();
        sys.refresh_cpu_frequency();
        let free_memory = sys.free_memory() as f64 / 1_073_741_824.0;
        let total_memory = sys.total_memory() as f64 / 1_073_741_824.0;
        let used_memory: f64 = sys.used_memory() as f64 / 1_073_741_824.0;

        let cpu_cores = sys.cpus().len();
        let cpus = sys.cpus();
        let avg_freq: u64 =
            cpus.iter().map(|cpu| cpu.frequency()).sum::<u64>() / cpus.len().max(1) as u64;

        let table = build_table(
            free_memory,
            total_memory,
            used_memory,
            &cpu_name,
            cpu_cores,
            avg_freq,
        );
        let lines: Vec<&str> = table.lines().collect();
        if !first_run {
            execute!(io::stdout(), cursor::MoveUp(8))?;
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
        thread::sleep(Duration::from_millis(args.interval));
    }
    Ok(())
}
