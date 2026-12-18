use beep_boop_bar::{config, focus, monitor, state, waybar};

fn usage() -> ! {
    eprintln!(
        "bbbar — OpenCode pixel indicator\n\
         \n\
         Usage:\n\
         \x20 bbbar monitor          run the state monitor (systemd service)\n\
         \x20 bbbar waybar-status     print traffic-light payload for waybar\n\
         \x20 bbbar waybar-agent      print buddy payload for waybar\n\
         \x20 bbbar focus             focus an OpenCode window or launch one\n"
    );
    std::process::exit(2);
}

fn main() {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_default();
    match command.as_str() {
        "monitor" => {
            let config = config::load_config(None);
            let state_file = config::state_dir().join("state.json");
            let manager = state::StateManager::new(state_file, config);
            let mut monitor = monitor::Monitor::new(manager);
            monitor.run();
        }
        "waybar-status" => waybar::waybar_status(),
        "waybar-agent" => waybar::waybar_agent(),
        "focus" => std::process::exit(focus::main()),
        "--version" | "-V" => println!("bbbar {}", env!("CARGO_PKG_VERSION")),
        _ => usage(),
    }
}
