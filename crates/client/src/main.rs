mod app;
mod art;
mod audio;
mod console;
mod paint;
mod scheme;
mod fx;
mod table;
mod net;
mod theme;
mod ui;
mod world3d;

use macroquad::prelude::*;

fn window_conf() -> Conf {
    Conf {
        window_title: "Battleship".to_string(),
        window_width: 1024,
        window_height: 768,
        high_dpi: true,
        sample_count: 4,
        window_resizable: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut app = app::App::new();
    loop {
        clear_background(BLACK);
        app.frame().await;
        next_frame().await;
    }
}
