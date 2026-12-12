//! GTK frontend for the synthetic tag grid.

mod ui;

use std::process::ExitCode;

use gtk::prelude::*;
use slop_media_organizer::{grid::Grid, synthetic::Synthetic};
use ui::MAX_ROWS;

const DEFAULT_ROWS: u32 = 50_000;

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

    let app = gtk::Application::builder()
        .application_id("io.github.viell_dev.SlopMediaOrganizer")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Media Organizer — Tag Grid")
            .default_width(1180)
            .default_height(720)
            .child(&ui::build(Grid::new(Box::new(Synthetic::new(rows)))))
            .build();
        window.present();
    });
    ExitCode::from(app.run())
}
