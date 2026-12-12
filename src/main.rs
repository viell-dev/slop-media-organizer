//! GTK frontend for the synthetic tag grid.

mod ui;

use std::{cell::Cell, process::ExitCode, rc::Rc};

use gtk::prelude::*;
use slop_media_organizer::{grid::Grid, synthetic::Synthetic};
use ui::Benchmark;

const DEFAULT_ROWS: u32 = 50_000;
const MAX_ROWS: u32 = 1_000_000;

fn main() -> ExitCode {
    let rows = match std::env::var("GRID_ROWS") {
        Ok(value) => {
            let Ok(rows @ 0..=MAX_ROWS) = value.parse::<u32>() else {
                eprintln!("GRID_ROWS must be an integer from 0 to {MAX_ROWS}");
                return ExitCode::FAILURE;
            };
            rows
        }
        Err(std::env::VarError::NotPresent) => DEFAULT_ROWS,
        Err(error) => {
            eprintln!("Could not read GRID_ROWS ({error})");
            return ExitCode::FAILURE;
        }
    };

    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let benchmark = match args.as_slice() {
        [] => None,
        [flag, kind] if flag == "--benchmark" && kind == "snapshot" => Some(Benchmark::Snapshot),
        [flag, kind] if flag == "--benchmark" && kind == "column-view" => {
            Some(Benchmark::ColumnView)
        }
        _ => {
            eprintln!("Usage: slop-media-organizer [--benchmark snapshot|column-view]");
            return ExitCode::FAILURE;
        }
    };
    let app = gtk::Application::builder()
        .application_id("io.github.viell_dev.SlopMediaOrganizer")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let success = Rc::new(Cell::new(benchmark.is_none()));
    app.connect_activate({
        let success = Rc::clone(&success);
        move |app| {
            if let Some(kind) = benchmark {
                ui::run_benchmark(app, rows, kind, &success);
            } else {
                let window = gtk::ApplicationWindow::builder()
                    .application(app)
                    .title("Media Organizer — Tag Grid")
                    .default_width(1180)
                    .default_height(720)
                    .child(&ui::build(Grid::new(Box::new(Synthetic::new(rows)))))
                    .build();
                window.present();
            }
        }
    });
    let code = app.run_with_args(&["slop-media-organizer"]);
    if success.get() {
        ExitCode::from(code)
    } else {
        ExitCode::FAILURE
    }
}
