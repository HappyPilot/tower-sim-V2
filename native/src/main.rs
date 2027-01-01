fn main() -> Result<(), String> {
    tower_event_experiment::run_cli(&std::env::args().collect::<Vec<_>>())
}
